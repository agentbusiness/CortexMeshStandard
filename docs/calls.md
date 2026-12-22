# Calls

`cortex-call` carries a call's voice, video, shared screens and control of a shared screen between
the computers of a mesh. An app says which rooms it has and who is in their calls (`Rooms`); its
clients (a page, a window) each hold a seat (`Seat`). Everything between computers goes over the
mesh's own encrypted live connections (`cortex/live/2`) and, where the app has one, the call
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
| `forwarder(room, call, tried)` | the call forwarder this call uses, after `tried` that could not be reached: a program (`Forwarder::Program { id, relay }`) or a member of the mesh (`Forwarder::Member`), or none; the same on every computer of the call |
| `forward(joined)` | a member asks this computer to hand on a call's media: an app that does gives it to its `cortex_call_forwarder::Forwarding`; unless it says otherwise the connection is closed |
| `present(room, call)` | who the app knows in the call and on which computer (`Present`: `In`, `Away`, `Out`); from memory, no await |
| `proofs(room)` | this computer's statements that it speaks for its participants in the room's call, and what else shows they belong in it; sent with every hello |
| `proven(room, node, proofs)` | the participants `node` proved it speaks for; asked before `members` |
| `members(room)` | who may be in the room's call now |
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
  Whom to dial is what the app says of who is in the call (`Rooms::present`), and every computer
  the forwarder lists (`members`): when neither of two computers heard from the app that the
  other is in the call, the list still brings them together. The list only says whom to dial; the
  check below decides. A listed computer the app does not show is taken up once for as long as it
  stays listed. Dialling tells it the room, the call and who is in it here, as any hello does; only
  members of the mesh are dialled. Without a forwarder only `Rooms::present` counts.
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
  `write_fresh`). A broken group asks the sender for a key frame, 1 s doubling to 8 s.
- **A companion.** A client may send a second voice and picture beside its own (`companion {on}`):
  an app's assistant drawn and spoken on one computer, say. Everyone's clients get it as a sender of
  its own, marked `companion`, with the name of the participant whose client sends it. It is
  nobody: it is not in `Rooms::present`, in the check or in any event, and the app says what it
  shows it as. It goes with the seat that sends it, so a client that comes back says `companion`
  again. It has its own encoder and packet numbers here, a place in the list as a participant has,
  and it goes whole to every computer, as a shared screen does: the client chooses its size. A build
  before 3.1.0 reads an empty name at its place and passes it by, and the forwarder needs nothing
  new for it.
- **Voice goes first** (`Pace`). A path that is sent more than it carries loses nothing at first:
  the network in between keeps it waiting, and the voice waits behind the pictures. Every path is
  looked at ten times a second for how much longer its round trip is than its own shortest, and for
  how long nothing came back. Pictures start at 400 kbit/s. While the path is at most 60 ms longer
  and what is allowed is used, they grow by half each second, up to 4.5 Mbit/s, and slowly near a
  rate that was too much in the last 15 s. From 120 ms, on 8 % loss, or when voice or video had to
  wait here, they shrink to three fifths. From 250 ms they stop: what is on its way is dropped, and
  they go again from a key frame once the path is below 100 ms. The voice is never stopped.
- **What the clients send.** The bits the weakest path takes go to every client here as `pressure
  {level, bitrate}`, for its camera, its shared screen and its companion together; the client changes its encoder's
  bit rate, and asks for no key frame for it. Computers that are sent to directly cap it too: 1.5
  Mbit/s from four of them, 400 kbit/s from six.
- **Paths.** Every path's kind, round trip and loss are looked at twice a second. `limit` in `links`
  says how far one is spared: 0 not at all (also while pictures only start small), 1 and 2 smaller
  pictures, 3 the smallest or none.
- **The rest of the mesh is kept small during a call** (`Mesh::spare_line`): members not heard of
  in the last ten minutes are not dialled until it ends.
- **Control.** A participant asks to use a sharer's pointer and keys; only the sharer's answer
  gives it, to one participant at a time. Everything is decided on the sharer's computer, and the
  input is posted there (macOS, Core Graphics at the HID tap; elsewhere control is unavailable).
  It ends at the sharer's own input, at take back, when the share changes or a seat or connection
  ends.
- **The forwarder.** Where the app has one, the hub connects to it as soon as someone is in the
  call here: it lists who is connected to it, and that list is how computers that heard nothing
  of each other find each other. A computer is sent this computer's media through it when the call has three
  computers or more, or when the only path to it is a relay, once both are connected to the
  forwarder and keys were told; a way must hold for 3 s before it is taken, the way back is taken
  at once. Computers hand media on to each other only on the same forwarder, so every computer of a
  call is to be told the same one. When the first the app names cannot be reached the next one it
  names is dialled at once, and the first is tried again every 30 s: when it answers, the computer
  moves over to it.
- **The carried way.** When a dial finds no way to a computer the forwarder lists, the forwarder
  carries the two. The one whose key sorts lower opens a session (the other asks it to, `ask`):
  each makes an X25519 key for it and signs it with its mesh key, over the call, both computers
  and the key it answers. From the two keys both derive one AES-256-GCM key each way, bound to all
  of that (HKDF-SHA256). The hellos, the check and every later control line then go sealed and
  numbered from 0; a line lost, repeated, out of turn or changed ends the session, and it is
  opened again after 1 s. Only a member of the mesh is answered. The forwarder sees that the two
  exchange lines, when, and how long they are; it cannot read, make up or replay one. It can
  withhold them, as it can the media. Voice and video to that computer go through the forwarder
  however small the call is, and its link shows as `relay`. A control line over 180 KiB is not
  carried. The two are dialled on, every 30 s while carried, and a connection replaces the session
  at once. Each wait while a session opens is 10 s at most.

## The wire

Integers are big-endian between computers and little-endian to and from clients. The bytes are
the same as before the engine moved into the SDK.

**Between computers** (`cortex/live/2`):
- The first bidirectional stream is the control stream: lines of JSON, each ending in `\n`,
  tagged by `t`: `hello {room, call, people, proofs, decodes, hub, companions}`, `people {people, proofs,
  decodes, companions}`, `keyframe {email, screen, companion}`, `control {from, to, action}`, `control_state {from, to,
  state}`, `input {from, to, event}`, `signal {from, data}`, `key {seal, sign}`, `key_again {}`, `large {people}`.
  `key_again` asks the reading computer to tell its `key` again: the writing computer got media
  of it through the forwarder that it could not open. `companions` is `[{place, email}]`: the places
  of `people` that are companions, whose names are empty there, and whose each is. One counts only
  at a place that is nobody's and for a participant that passed the check, one for each.
- Voice: one datagram `[0x01][place][number u16][opus packet]`.
- Video: one unidirectional stream per group, headed `[length u16][json {index, config,
  screen}]`, then frames `[length u32][layer][key][timestamp u64][frame]`.

**To the forwarder** (ALPN `<software>/forward/1`, the software being `Config::software`):
- A member of the mesh that forwards is dialled on `cortex/live/2` instead; its first line, `join`,
  tells it from a call's own connection, and everything after it is the same.
- A control stream of JSON lines: `join {room}` (the call's name on the forwarder: hex SHA-256 of
  `<software> call forwarding 1\n`, the room, `\n` and the call; `forward_room`), `to {nodes}`,
  `members {members: [{node, slot}]}`, `keyframe {place, kind}`, `members_again {}` (a computer
  got media under a number it cannot place: the forwarder sends it alone `members` again),
  `carry {node, line}` (a line for `node`, handed to it with `node` the sender; `line` is `ask {}`,
  `open {key, signature}`, `opened {to, key, signature}`, `sealed {session, number, sealed}` or
  `close {session}`, tagged by `t`; keys and signatures in hexadecimal, `sealed` in base64). A
  build or a forwarder before 2.6.0 skips it.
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
  input as JSON; `0x05` and 960 samples, `0x06` and a frame as the camera's (its companion).
- Text from the client, tagged by `t`: `hello {decodes}`, `state {muted, camera, screen}`,
  `companion {on}`, `keyframe {index, screen}`, `large {indexes}`, `control {to, action}`, `control_answer {to,
  allow}`, `control_end`, `signal {data}`.
- Binary to the client: `0x01 [index]` and samples; `0x02` or `0x03 [index][key][timestamp]
  [config length][config]` and the frame.
- Text to the client: `senders {senders: [{index, email, name, companion}]}`, `decodable`,
  `keyframe {screen, companion}`, `pressure {level, bitrate}`, `links {links}`,
  `signal`, `control`, `control_request`, `control_area`, `control_unavailable`.
