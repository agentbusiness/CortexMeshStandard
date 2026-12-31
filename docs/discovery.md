# Identity, membership and finding each other

## Identity

Each app installation is a node with one Ed25519 key, made on first start and kept in the Keychain
(macOS) or the Secret Service (Linux) under `<app> mesh identity`, the home folder as account. A
node id is the public key in hex. The key never leaves the store; a model never holds it. On macOS the store is
always the login Keychain of the account the app runs as, found from the account database: an
app started with another `HOME` keeps its key there too, and macOS never asks for a Keychain. An app
may give the mesh a store of its own before the mesh starts (`identity::use_store`, a `get` and a
`set` by service and account): every key and secret of the mesh is kept there then, never in a
file. On iOS and Android, where the SDK reaches no store, the app gives one (its Keychain, the
Android Keystore); a store whose app has one home at a path that may move may name an item by its
service alone.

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
  rollback by its length and last hashes kept in the Keychain.

## Pairing

Two computers join with a four-word code (256 words, 32 bits). The joiner opens `cortex/pair/3`
to the inviter (found on the local network by mDNS, or named by the invitation's ticket); both run
SPAKE2 over the code, and the confirmation covers both connection keys, so a relay in the middle
fails. The joiner sends its signed record; the inviter adds it to the membership log and answers
with the network's id. One invitation admits one joiner and allows three attempts. The joiner then
connects as the member it is and reads the log, in parts and without a deadline.

## Membership

The membership log is signed and held whole by every member (about 500 bytes an entry). Each entry says
what changed (a member added or renamed, a computer brought in, a network linked, a member
revoked), who signed it and the hashes of the entries it follows. A node is a member when the log
says so; a connection from any other key is closed at once.

**The log is a set.** Two members that write at the same moment make two entries that follow the
same one; the next entry follows both. Copies are joined by putting the entries of both together:
nothing is signed again, and whoever holds the same entries reads the same membership, whatever
order they came in. A removal cuts what the removed key said that the removal had not seen.

- A change goes to the members connected here (`mesh.log.put`), and each passes on what was new to
  it.
- Members that become neighbours compare their heads (`mesh.log.heads`); only what one of them lacks
  travels (`mesh.log.pull`, `mesh.log.put`).
- Removals come first: a computer that starts or wakes compares its log with another member before
  it answers a member's request, and waits for that at most 3 seconds.

Logs of versions before 3 are read as they are.

## Connections

A computer is not connected to every member. It keeps a few **neighbours**, which pass news, changes
of the log and packets on for each other, and dials any other member when it needs it; such a
connection is let go two minutes after its last use. What a computer spends to be in the network
does not depend on how many members there are.

**Contacts** (`news.rs`). Each computer says to the whole network how it is reached and what it offers
(`mesh::Contact`: its addresses and relays, whether anyone can dial it, whether it is always on, the
neighbours that pass packets on to it, its software, and `model:<tag>`, `service:<name>`,
`lent:<category>`, `projects`, `previews`). The item is signed and goes from neighbour to neighbour. It is said when the
computer comes, when it changes and every 30 minutes, and runs out after 70. `Mesh::online(node)`
says whether a member is there; `Mesh::offering(offers)` who offers something, and
`mesh.peers {offers, software, nearest}` gives those members with their cards, the nearest first. A computer that
closes says so; one that goes without a word is reported by its neighbours. An app says and hears
topics of its own with `Mesh::publish_news` and `Host::news`.

**Neighbours** (`neighbours.rs`). A computer looks for six: two that are always on, one on its own
network, one that anyone can dial, and the rest by lot, of two the steadier. The lot holds the
network together: no group that closes at the same time leaves a part on its own. Both agree
(`mesh.near`); one takes at most 64, 8 on its battery, 400 when it is always on, and names others
when it is full. A computer is always on when the app says so (`Mesh::set_server`) with a proof the
other members' apps accept (`Host::server_stands`).

**What is remembered.** Up to 400 members this computer met: how they were reached, at which hours
they were there, how often their connection broke, how far they are. It is this computer's own
experience, told to nobody, kept in the setting `mesh.known`. It says whom to dial first when a
computer starts and knows of nobody.

**Members that are away.** Nobody can know which will come back, so what dialing them costs does not
grow with how many there are. While a computer knows of nobody that is there, 16 dials may go
unanswered at once and then one every 30 seconds; once it has a neighbour, one every 5 minutes, so
that two parts of a network that lost each other find each other again, and none during a call
(`Mesh::spare_line`). A member that does not answer is left alone for 15 seconds, doubling up to 10
minutes, until a new contact of it is heard.

**The way to a member** (`passing.rs`), the best first: direct (on the local network, by its public
address, or through both networks' openings), passed on by a neighbour of both, through a relay.
A member that passes packets on sees their size and nothing else: the connection is sealed between
its two ends. It passes on between its own neighbours only, over direct connections only, and at
most 2 MB a second to each. Once there is a direct path the connection moves to it. Relays are
what the app declares (its config's `relays`, else the person's); no public relay is used unless
declared.

A computer that wakes from sleep is in touch again at once (`Mesh::wake`): it looks at its
network again, closes the connections nothing was heard on for 10 seconds, says its contact again
and looks for neighbours. The app calls it when it learns of a wake or an unlocked screen; the mesh's
own 15-second round calls it when its wall clock ran more than 30 seconds ahead of its monotonic
clock, which stands still while the computer sleeps.

| ALPN | Carries |
|---|---|
| `cortex/frame/2` | requests between members, one stream each; datagrams are packets passed on |
| `cortex/pair/3` | the pairing exchange |
| `cortex/preview/1` | a member's look at a running app shared with it |
| `cortex/gateway/1` | the share gateway reaching back on a connection this computer opened |
| `cortex/live/2` | a member's live connection, when the app serves one |

An app on a version before 3 is told that it must be updated; the two do not talk.
