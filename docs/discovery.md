# Identity, pairing and membership

## Identity

Each app installation is a node with one Ed25519 key, made on first start and kept in the Keychain
(macOS) or the Secret Service (Linux) under `<app> mesh identity`, the home folder as account. A
node id is the public key in hex. The key never leaves the store; a model never holds it. On macOS the store is
always the login Keychain of the account the app runs as, found from the account database: an
app started with another `HOME` keeps its key there too, and macOS never asks for a Keychain.

Every app of this person on one computer also reads one **machine key** (`cortex-network machine`).
It never connects; it signs the apps of its own computer into the network, so an app that starts
while the others are closed takes its place without an invitation.

## The computer

`cortex_local` owns what is this person's on a computer:

- the cortex-network folder `~/.cortex-network` (0700; `CORTEX_NETWORK_DIR` moves it), used only
  when it is this person's alone;
- `apps/<software>-<node>.json` (0600): every running app declares itself there — node, software,
  name, home folder, process id, loopback addresses. The others dial it over loopback. A file whose
  process is gone is ignored.
- `network.json`: the membership log as the app that changed it last left it, guarded against
  rollback by a hash kept in the Keychain.

## Pairing

Two computers join with a four-word code (256 words, 32 bits). The joiner opens `cortex/pair/2`
to the inviter (found on the local network by mDNS, or named by the invitation's ticket); both run
SPAKE2 over the code, and the confirmation covers both connection keys, so a relay in the middle
fails. The joiner sends its signed record; the inviter answers with the membership log extended by
it. One invitation admits one joiner and allows three attempts.

## Membership

The membership log is signed, append-only and held by every member. Each entry says what changed
(a member added or renamed, its addresses, a member revoked), who signed it and the hash of the
entry before. A node is a member when a valid chain says so; a connection from any other key is
closed at once. A removal takes effect from a point of the chain: what the removed key said after
it, and whoever it admitted after it, counts for nothing.

## Connections

One QUIC connection per member (iroh): direct on the local network, hole-punched or relayed
elsewhere. Relays are what the app declares (its config's `relays`, else the app's declared
default); no public relay is used unless declared.

A computer that wakes from sleep reaches its members again at once (`Mesh::wake`): it looks at its
network again, closes the connections nothing was heard on for 10 seconds and dials the members
not connected (below). The app calls it when it learns of a wake or an unlocked screen; the mesh's own
15-second round calls it when its wall clock ran more than 30 seconds ahead of its monotonic clock,
which stands still while the computer sleeps.

**Members that are away** (`reach.rs`). In a large network most members can be away at any moment,
and the membership never says which will come back, so what calling them costs does not grow with
how many there are. A member that does not answer is called again after 15 seconds, then 30, then
60, doubling up to 10 minutes. Of those that are due, at most one unanswered call is made every 30
seconds: to the member heard of most recently and, every other time, to the one not tried for
longest, so every member is called again in the end. At the start, after a wake, a change of
network or a join, the waits start over and up to 16 unanswered calls are made at once, at most
every two minutes. Every member that answers makes room for the next call, so a network that is on is
connected at once. A member that comes back does the same from its side, which is how it is usually
reached. While some are away, one connected member is asked every ten minutes whom it reaches
(`mesh.reached`, `{nodes}`; a member without it answers nothing), and those are called first. When
each member was last connected is kept in the setting `mesh.heard`.

| ALPN | Carries |
|---|---|
| `cortex/frame/1` | requests between members, one stream each |
| `cortex/pair/2` | the pairing exchange |
| `cortex/preview/1` | a member's look at a running app shared with it |
| `cortex/gateway/1` | the share gateway reaching back on a connection this computer opened |
| `cortex/live/1` | a member's live connection, when the app serves one |
