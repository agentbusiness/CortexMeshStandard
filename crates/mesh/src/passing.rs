//! Passing on: a member that cannot be dialed is reached through a neighbour of it that can.
//!
//! Two computers behind networks that let nobody in need a third that both reach. A relay is such a
//! third; so is any member that can be dialed, and it is nearer and nobody has to run it. A member
//! says which of its neighbours pass its packets on (its contact's `via`, [`crate::news`]); the one
//! that dials it names such a *way* among its addresses, beside the direct ones and the relays.
//!
//! A way is a path of the connection as any other: iroh sends its packets on it, sees how fast it
//! is, uses it to make the two computers open their networks for each other, and moves to the
//! direct path once there is one. The packets are sealed between the two ends; the member that
//! passes them on sees their size and nothing else.
//!
//! On the wire a packet is a datagram on the connection the two neighbours already have: `kind`
//! (1 byte: [`ASKED`] to the one that passes it on, [`PASSED`] from it), the other end's key (32
//! bytes), the packet's number (2 bytes), the part and the number of parts (1 byte), then up to
//! [`PART`] bytes. A lost part loses its packet, as on any path.
//!
//! A member passes packets on between its neighbours only, over direct connections only (never over
//! another way, so a packet takes one step), and at most [`MOST_PER_SECOND`] to each.

use crate::service::lock;
use bytes::{BufMut, Bytes, BytesMut};
use iroh::endpoint::Connection;
use iroh::endpoint::transports::{Addr, CustomEndpoint, CustomSender, CustomTransport, PathSelection, PathSelectionContext, PathSelector, RecvInfo, Transmit};
use iroh::{EndpointId, TransportAddr};
use iroh_base::CustomAddr;
use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicU16, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

/// This transport's id in an address ("cortex").
const TRANSPORT: u64 = 0x636f_7274_6578;
/// The kinds of datagrams.
const ASKED: u8 = 1;
const PASSED: u8 = 2;
const HEADER: usize = 36;
/// The bytes of one part: with its header it fits a datagram of any connection, also one whose
/// packets are no larger than the smallest the protocol allows.
const PART: usize = 1000;
const MOST_PARTS: usize = 15;
/// Packets waiting for their other parts, and packets waiting to be read.
const UNFINISHED: usize = 256;
const WAITING: usize = 1024;
/// Bytes a member passes on to one neighbour in a second.
const MOST_PER_SECOND: f64 = 2_000_000.0;
/// A path is left for another of its kind only when that one is faster by this much.
const FASTER: Duration = Duration::from_millis(5);
/// What IPv6 may be slower by and still be taken.
const IPV6_FIRST: Duration = Duration::from_millis(3);

type Key = [u8; 32];

/// The address of `node` through `passer`.
pub(crate) fn way(passer: &EndpointId, node: &EndpointId) -> TransportAddr {
    TransportAddr::Custom(address(passer.as_bytes(), node.as_bytes()))
}

fn address(passer: &Key, node: &Key) -> CustomAddr {
    CustomAddr::from_parts(TRANSPORT, &[passer.as_slice(), node.as_slice()].concat())
}

fn ends(addr: &CustomAddr) -> Option<(Key, Key)> {
    let (passer, node) = addr.data().split_at_checked(32)?;
    Some((passer.try_into().ok()?, node.try_into().ok()?))
}

#[derive(Debug)]
struct Packet {
    from: CustomAddr,
    data: Bytes,
}

/// The parts of one packet that came so far.
#[derive(Debug)]
struct Parts {
    came: usize,
    parts: Vec<Option<Bytes>>,
}

/// The direct connections packets are passed on over, and the packets on their way here.
#[derive(Debug)]
pub(crate) struct Passing {
    ways: Mutex<HashMap<Key, Connection>>,
    /// What each neighbour may still be passed, and when that was counted.
    allowed: Mutex<HashMap<Key, (f64, Instant)>>,
    unfinished: Mutex<HashMap<(CustomAddr, u16), Parts>>,
    number: AtomicU16,
    arrived: mpsc::Sender<Packet>,
    reader: Mutex<Option<mpsc::Receiver<Packet>>>,
}

impl Default for Passing {
    fn default() -> Passing {
        let (arrived, reader) = mpsc::channel(WAITING);
        Passing { ways: Mutex::default(), allowed: Mutex::default(), unfinished: Mutex::default(), number: AtomicU16::new(0), arrived, reader: Mutex::new(Some(reader)) }
    }
}

impl Passing {
    /// The connections that are direct now.
    pub fn set_ways(&self, direct: impl Iterator<Item = Connection>) {
        let ways: HashMap<Key, Connection> = direct.map(|connection| (*connection.remote_id().as_bytes(), connection)).collect();
        lock(&self.allowed).retain(|node, _| ways.contains_key(node));
        *lock(&self.ways) = ways;
    }

    /// Whether packets can go over the connection to `passer`.
    pub fn leads_to(&self, passer: &EndpointId) -> bool {
        lock(&self.ways).contains_key(passer.as_bytes())
    }

    fn connection(&self, node: &Key) -> Option<Connection> {
        lock(&self.ways).get(node).cloned()
    }

    /// One packet to `node` through `passer`. What cannot be sent is lost, as on any path.
    fn send(&self, passer: &Key, node: &Key, packet: &[u8]) {
        let parts = packet.len().div_ceil(PART);
        if parts == 0 || parts > MOST_PARTS {
            return;
        }
        let Some(connection) = self.connection(passer) else { return };
        let number = self.number.fetch_add(1, Ordering::Relaxed);
        for (part, bytes) in packet.chunks(PART).enumerate() {
            let mut datagram = BytesMut::with_capacity(HEADER + bytes.len());
            datagram.put_u8(ASKED);
            datagram.put_slice(node);
            datagram.put_u16(number);
            datagram.put_u8((part << 4 | parts) as u8);
            datagram.put_slice(bytes);
            let _ = connection.send_datagram(datagram.freeze());
        }
    }

    /// A datagram came from the neighbour `from`: to be passed on, or passed on to this computer.
    pub fn received(&self, from: &EndpointId, datagram: Bytes) {
        if datagram.len() <= HEADER {
            return;
        }
        let Ok(node) = Key::try_from(&datagram[1..33]) else { return };
        match datagram[0] {
            ASKED => {
                let Some(connection) = self.connection(&node).filter(|_| self.may_pass(&node, datagram.len())) else { return };
                let mut onward = BytesMut::from(&datagram[..]);
                onward[0] = PASSED;
                onward[1..33].copy_from_slice(from.as_bytes());
                let _ = connection.send_datagram(onward.freeze());
            }
            PASSED => {
                let number = u16::from_be_bytes([datagram[33], datagram[34]]);
                let (part, parts) = (usize::from(datagram[35] >> 4), usize::from(datagram[35] & 15));
                let from = address(from.as_bytes(), &node);
                if let Some(data) = self.finished(&from, number, part, parts, datagram.slice(HEADER..)) {
                    let _ = self.arrived.try_send(Packet { from, data });
                }
            }
            _ => {}
        }
    }

    fn may_pass(&self, node: &Key, bytes: usize) -> bool {
        let mut allowed = lock(&self.allowed);
        let now = Instant::now();
        let (left, at) = allowed.entry(*node).or_insert((MOST_PER_SECOND, now));
        *left = (*left + now.duration_since(*at).as_secs_f64() * MOST_PER_SECOND).min(MOST_PER_SECOND);
        *at = now;
        let may = *left >= bytes as f64;
        if may {
            *left -= bytes as f64;
        }
        may
    }

    /// The whole packet, once its last part came.
    fn finished(&self, from: &CustomAddr, number: u16, part: usize, parts: usize, bytes: Bytes) -> Option<Bytes> {
        if part >= parts {
            return None;
        }
        if parts == 1 {
            return Some(bytes);
        }
        let mut unfinished = lock(&self.unfinished);
        let place = (from.clone(), number);
        if unfinished.len() >= UNFINISHED && !unfinished.contains_key(&place) {
            // Packets whose other parts were lost.
            unfinished.clear();
        }
        let held = unfinished.entry(place.clone()).or_insert_with(|| Parts { came: 0, parts: vec![None; parts] });
        let slot = held.parts.get_mut(part)?;
        if slot.replace(bytes).is_none() {
            held.came += 1;
        }
        if held.came < held.parts.len() {
            return None;
        }
        let held = unfinished.remove(&place)?;
        Some(held.parts.into_iter().flatten().flatten().collect())
    }
}

/// The transport iroh binds.
#[derive(Debug)]
pub(crate) struct PassedOn(pub Arc<Passing>);

impl CustomTransport for PassedOn {
    fn bind(&self) -> io::Result<Box<dyn CustomEndpoint>> {
        let reader = lock(&self.0.reader).take().ok_or_else(|| io::Error::other("bound already"))?;
        Ok(Box::new(Passed { passing: self.0.clone(), reader, addrs: n0_watcher::Watchable::new(Vec::new()), read: Vec::new() }))
    }
}

#[derive(Debug)]
struct Passed {
    passing: Arc<Passing>,
    reader: mpsc::Receiver<Packet>,
    /// None: a member's contact says which ways lead to it.
    addrs: n0_watcher::Watchable<Vec<CustomAddr>>,
    read: Vec<Packet>,
}

impl CustomEndpoint for Passed {
    fn watch_local_addrs(&self) -> n0_watcher::Direct<Vec<CustomAddr>> {
        self.addrs.watch()
    }

    fn create_sender(&self) -> Arc<dyn CustomSender> {
        Arc::new(Sender(self.passing.clone()))
    }

    fn poll_recv(&mut self, cx: &mut Context, bufs: &mut [io::IoSliceMut<'_>], metas: &mut [noq_udp::RecvMeta], recv_infos: &mut [RecvInfo]) -> Poll<io::Result<usize>> {
        if bufs.is_empty() {
            return Poll::Ready(Ok(0));
        }
        loop {
            match self.reader.poll_recv_many(cx, &mut self.read, bufs.len()) {
                Poll::Pending => return Poll::Pending,
                Poll::Ready(0) => return Poll::Ready(Err(io::Error::other("closed"))),
                Poll::Ready(_) => {}
            }
            let mut filled = 0;
            for packet in self.read.drain(..).filter(|packet| !packet.data.is_empty()) {
                let len = packet.data.len();
                if len > bufs[filled].len() {
                    continue;
                }
                bufs[filled][..len].copy_from_slice(&packet.data);
                metas[filled].len = len;
                metas[filled].stride = len;
                recv_infos[filled] = RecvInfo::new(packet.from, None);
                filled += 1;
            }
            if filled > 0 {
                return Poll::Ready(Ok(filled));
            }
        }
    }
}

#[derive(Debug)]
struct Sender(Arc<Passing>);

impl CustomSender for Sender {
    fn is_valid_send_addr(&self, addr: &CustomAddr) -> bool {
        addr.id() == TRANSPORT && ends(addr).is_some()
    }

    fn poll_send(&self, _cx: &mut Context, dst: &CustomAddr, _src: Option<&CustomAddr>, transmit: &Transmit<'_>) -> Poll<io::Result<()>> {
        if let Some((passer, node)) = ends(dst) {
            for packet in transmit.contents.chunks(transmit.segment_size.unwrap_or(transmit.contents.len()).max(1)) {
                self.0.send(&passer, &node, packet);
            }
        }
        Poll::Ready(Ok(()))
    }
}

/// Which path a connection uses: a direct one before one passed on by a neighbour, and that before
/// a relay, each time the fastest; a path in use is kept until another is clearly faster.
#[derive(Debug)]
pub(crate) struct Nearest;

impl PathSelector for Nearest {
    fn select(&self, ctx: &PathSelectionContext<'_>) -> PathSelection {
        let current = ctx.current();
        let mut best = None;
        let mut used = None;
        for path in ctx.paths() {
            let Some(stats) = path.stats() else { continue };
            let key = match path.network_path().remote() {
                Addr::Ip(addr) if addr.is_ipv4() => (0, stats.rtt + IPV6_FIRST),
                Addr::Ip(_) => (0, stats.rtt),
                Addr::Custom(_) => (1, stats.rtt),
                Addr::Relay(..) => (2, stats.rtt),
            };
            if Some(path.network_path()) == current && used.is_none_or(|used| key < used) {
                used = Some(key);
            }
            if best.as_ref().is_none_or(|(_, best)| key < *best) {
                best = Some((path, key));
            }
        }
        let mut selection = PathSelection::none();
        if let Some((path, key)) = best
            && used.is_none_or(|used| used.0 != key.0 || key.1 + FASTER <= used.1)
        {
            selection.set(&path);
        }
        selection
    }
}
