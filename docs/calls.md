# Calls

`cortex-call` carries a call's voice, video, shared screens and control of a shared screen between
the computers of a mesh. An app says which rooms it has and who is in their calls (`Rooms`); its
clients (a page, a window) each hold a seat (`Seat`). Everything between computers goes over the
mesh's own encrypted live connections (`cortex/live/1`) and, where the app has one, the call
forwarder (`docs/relay.md`). No outside service is involved.

## What an app does

1. Make one engine: `Calls::new(Arc<dyn Rooms>)`.
2. Open a call's hub when someone is in it here: `Calls::open(room, call)`.
3. Give each client a seat: `Calls::seat(room, call, who)` gives a `Seat` and a receiver of
   `SeatOut` (text or binary for the client). The client's messages go to `Seat::text` and
   `Seat::binary`; dropping the seat is the client gone.
4. Hand the engine each live connection another computer dials: in `Host::serve_live`, call
   `Calls::serve_live(node, connection)`.
5. Tell it when a room changes: `Calls::changed(Some(room), members)` (`members`: the room's
   members changed, not only who is in its call); `None` for every room.
6. `Calls::on_here()` says whether someone is in a call on this computer.

## The trait

`Rooms` is all the engine asks of an app. Participants are named everywhere by the app's key for
them, the same text on every computer.

| Method | Answers |
|---|---|
| `mesh()` | the mesh this computer is on now |
| `forwarder()` | the call forwarder to use (`Forwarder { id, relay }`), or none |
| `present(room, call)` | who the app knows in the call and on which computer (`Present`: `In`, `Away`, `Out`); from memory, no await |
| `proofs()` | this computer's statements that it speaks for its participants, sent with every hello |
| `proven(node, proofs)` | the participants `node` proved it speaks for |
| `members(room)` | the room's members now |
| `names()` | how seats show each participant (`Shown { id, name }`) |
| `key(named)` | the app's key for a participant as a client names them |
| `happened(room, call, event)` | an `Event` for the app to keep or show; it does not wait |

The events: `Opened` and `Closed` (the call's hub here), `Back`, `Away` and `Alone` (a seat came
back, closed with others in the call, or closed with nobody else in it), `State` (a client's
microphone, camera and share), `Removed` (no longer a member), `Reachable` (a peer's connection
came up or was lost), `Named` (who a checked connection says is in the call there) and `Absent`
(a peer answered that nobody is in the call there). The app turns them into its own presence.

## The hub

Each call someone is in on this computer has one hub: an actor that owns everything of the call's
media here and is the only thing that touches it. It ends when nobody is in the call here.

- **Seats.** A client sends 20 ms frames of 48 kHz mono PCM and video it encoded itself, and gets
  the other participants' PCM and video, each sender under an index the hub announces
  (`senders`). A second seat of the same participant replaces the first.
- **Who dials.** Of two computers, the one whose key sorts lower dials at once; the other dials
  too when no connection came within 3 s. Of two connections between the same two hubs, the lower
  one's dial stays; a connection from a new hub of the same computer always replaces the old one.
  After a loss each dials again, waiting 1 s, then up to 8 s, while both are in the call.
- **The check.** Both say hello first: the room, the call, the participants they are in it for,
  the statements for them, and the codecs they decode. Each checks that every participant named is
  a member of the room now and that the other computer proved it speaks for them; otherwise the
  connection closes. It runs again on every change of the room's members and on every `people`
  line.
- **Voice.** Opus (libopus 1.6.1), 64 kbit/s, with a second of Deep Redundancy (DRED) in each
  packet; one datagram per 20 ms. A gap is rebuilt from the next packet's redundancy and concealed
  where that does not reach. A packet is not sent to a computer that already has about a tenth of
  a second of voice waiting.
- **Video.** Passed on as the client encoded it, one unidirectional stream per group of pictures.
  A camera goes whole to a computer that shows it large and otherwise in its base layer alone;
  shared screens always go whole. At most eight frames wait per path; a key frame always gets in,
  drops what waits of the old group and ends a write of it under way (`VideoLine`,
  `write_fresh`). A path that falls behind gets fewer layers, and a broken group asks the sender
  for a key frame, 1 s doubling to 8 s.
- **Paths.** Every path is looked at twice a second (kind, round trip, loss, waiting). A troubled
  path is spared a step at a time (`limit` 1 to 3) and the clients here send at the size the
  weakest path takes (`pressure`).
- **Control.** A participant asks to use a sharer's pointer and keys; only the sharer's answer
  gives it, to one participant at a time. Everything is decided on the sharer's computer, and the
  input is posted there (macOS, Core Graphics at the HID tap; elsewhere control is unavailable).
  It ends at the sharer's own input, at take back, when the share changes or a seat or connection
  ends.
- **The forwarder.** Where the app has one, the hub connects to it as soon as another computer is
  in the call. A computer is sent this computer's media through it when the call has three
  computers or more, or when the only path to it is a relay, once both are connected to the
  forwarder and keys were told; a way must hold for 3 s before it is taken, the way back is taken
  at once.

## The wire

Integers are big-endian between computers and little-endian to and from clients. The bytes are
the same as before the engine moved into the SDK.

**Between computers** (`cortex/live/1`):
- The first bidirectional stream is the control stream: lines of JSON, each ending in `\n`,
  tagged by `t`: `hello {room, call, people, proofs, decodes, hub}`, `people {people, proofs,
  decodes}`, `keyframe {email, screen}`, `control {from, to, action}`, `control_state {from, to,
  state}`, `input {from, to, event}`, `signal {from, data}`, `key {seal, sign}`, `key_again {}`, `large {people}`.
  `key_again` asks the reading computer to tell its `key` again: the writing computer got media
  of it through the forwarder that it could not open.
- Voice: one datagram `[0x01][place][number u16][opus packet]`.
- Video: one unidirectional stream per group, headed `[length u16][json {index, config,
  screen}]`, then frames `[length u32][layer][key][timestamp u64][frame]`.

**To the forwarder** (ALPN `<software>/forward/1`, the software being `Config::software`):
- A control stream of JSON lines: `join {room}` (the call's name on the forwarder: hex SHA-256 of
  `<software> call forwarding 1\n`, the room, `\n` and the call; `forward_room`), `to {nodes}`,
  `members {members: [{node, slot}]}`, `keyframe {place, kind}`, `members_again {}` (a computer
  got media under a number it cannot place: the forwarder sends it alone `members` again).
- Voice: `[0x01][place][counter u64][sealed][signature]`, what is sealed being `[number
  u16][packet]`.
- Video: a stream headed `[kind][place]`, frames `[length u32][layer][key][counter u64][sealed]
  [signature]`, what is sealed being `[timestamp u64][config length u16][config][frame]`.
- The forwarder puts the sender's slot in front of what it hands on.
- Sealing is AES-256-GCM under a key each hub makes for the call; the signature is Ed25519 over
  `<software> call media 1\n`, the header and the sealed bytes. Both keys go only to the other
  computers, on the control stream (`key`), never to the forwarder.
- Forwarded media that cannot be opened is passed by, logged once in a call for each number and
  reason, and what is missing is asked for again at most every 2 s: `members_again` when its
  number names nobody, `key_again` to its sender when its keys are missing or do not open it.
  A build or a forwarder before 2.5.0 skips these lines.

**To and from a client** (`Seat`):
- Binary from the client: `0x01` and 960 samples; `0x02` (camera) or `0x03` (screen) and
  `[layer][key][timestamp u64][config length u16][config json]` and the frame; `0x04` and one
  input as JSON.
- Text from the client, tagged by `t`: `hello {decodes}`, `state {muted, camera, screen}`,
  `keyframe {index, screen}`, `large {indexes}`, `control {to, action}`, `control_answer {to,
  allow}`, `control_end`, `signal {data}`.
- Binary to the client: `0x01 [index]` and samples; `0x02` or `0x03 [index][key][timestamp]
  [config length][config]` and the frame.
- Text to the client: `senders`, `decodable`, `keyframe`, `pressure {level}`, `links {links}`,
  `signal`, `control`, `control_request`, `control_area`, `control_unavailable`.
