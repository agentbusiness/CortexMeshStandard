use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};

/// The temporal layers counted apart; a higher one counts with the last.
const LAYERS: usize = 4;

/// What one computer's path takes of everything the forwarder has for it, set by `watch_down` and
/// read for every frame.
pub(crate) struct Downlink {
    /// Much waits on its path: it is sent no picture, only voice.
    pub stopped: AtomicBool,
    /// The highest temporal layer it is sent.
    pub top: AtomicU8,
    /// Something had to wait since the last look.
    pub behind: AtomicBool,
    /// Bytes of pictures there were for it, by temporal layer, sent or not.
    offered: [AtomicU64; LAYERS],
}

impl Downlink {
    pub(crate) fn new() -> Downlink {
        Downlink { stopped: AtomicBool::new(false), top: AtomicU8::new(u8::MAX), behind: AtomicBool::new(false), offered: Default::default() }
    }

    /// A frame of `layer` there was for this computer.
    pub(crate) fn offer(&self, layer: u8, bytes: usize) {
        self.offered[usize::from(layer).min(LAYERS - 1)].fetch_add(bytes as u64, Ordering::Relaxed);
    }

    /// The highest layer up to which what was offered since the last call, over `seconds`, fits
    /// in `rate` bits a second: the base layer at least, and everything when all of it fits.
    pub(crate) fn fits(&self, rate: u32, seconds: f64) -> u8 {
        let most = f64::from(rate) * seconds / 8.0;
        let mut sum = 0;
        let mut top = u8::MAX;
        for (layer, offered) in self.offered.iter().enumerate() {
            sum += offered.swap(0, Ordering::Relaxed);
            if top == u8::MAX && layer > 0 && sum as f64 > most {
                top = layer as u8 - 1;
            }
        }
        top
    }
}
