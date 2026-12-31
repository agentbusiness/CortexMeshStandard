# Changelog

## 3.2.1

- **Rust 1.99.1** (`rust-toolchain.toml`; `cortex-mesh` `rust-version = "1.99"`): the SDK builds
  with Rust 1.99.1, and `cortex-mesh` needs at least Rust 1.99. A member's count of open calls is
  lowered with `AtomicU32::try_update`, the new name of `fetch_update`, so building it gives no
  deprecation warning. Nothing on the wire changed. An app that builds `cortex-mesh` uses Rust 1.99
  or newer.

## 3.2.0

- **Several plugins in one process** (`cortex-protocol`; `docs/protocol.md`): `run_plugin_with(hello,
  plugin, env, stream)` serves a plugin on a stream its caller made, with the `PluginEnv` its caller
  gives; nothing is read from the process's environment. `run_plugin` reads the environment,
  connects and calls it.
- **The frame's token in the plugin's environment** (`PluginEnv::frame_token`; `docs/protocol.md`):
  the token of a frame that lets its mesh connect as a client (a member's model or window).
  `PluginEnv::from_env` reads it from `CORTEX_FRAME_TOKEN`; a process that runs several plugins
  gives it to its mesh's `PluginEnv`, so it is in no variable of the process. The mesh plugin reads
  it there only. `PluginEnv`'s `Debug` never prints it.
- **The app's own secret store** (`cortex_mesh::identity::use_store`, `SecretStore`;
  `docs/discovery.md`): an app gives the mesh its store before the mesh starts, and the node key,
  the machine key and the shared log's guard are kept there, on any system, never in a file; a key
  an older version left in a file is moved in once and the file deleted. On iOS and Android the
  system has no store the SDK reaches: there the app gives one (without it the mesh has no key),
  where before the key went to `<home>/mesh/node.key`.
- **More things to share** (`service::SCOPE_PARAMS`; `docs/services.md`): `pictures_id`
  (`pictures:`), `render_id` (`render:`), `document_id` (`document:`), `part_id` (`part:`) and
  `session_id` (`session:`) name a scope as `preview_id` and `mockup_id` do, so shares and guest
  links reach them. A scope nobody shared keeps the rules from before.
- **A guest link may have a name** (`GuestInviteParams::name`, at most 80 characters): kept with the
  link (`GuestLink.name`), listed in `GuestInfo::name`, and carried by the guest's calls as
  `caller.name` (`Guest` when the link has none; `caller.node` is `guest:<link key, 12 characters>`).
- **Files for the person** (`cortex-mesh`; `docs/app.md`, *Files a member sends*): `mesh.file.send`
  takes `to_person`; such a file lands in the member's `mesh/received/` and the member publishes
  `mesh.file.received {member, member_name, name, path, bytes}`. Every file keeps its own name
  (`<sha256>/<name>`), and a member takes files from the members that may work on it also while it
  lends nothing.
- **An app's own part of its mesh plugin** (`cortex_mesh::frame::main_with`, `Extra`): methods of the
  `mesh` category it answers itself, the mesh's events it is told of, and the methods of its own a
  member may call on this computer as its window would (`Host::serves_members`, exact names, beside
  the person's `serve_members` prefixes). `frame::serve_with(config, plugin, amend, extra, env,
  stream)` runs that plugin as a task of a process that runs several, on `run_plugin_with`.
- **A model call's price** (`model::Usage::cost_usd`): what the call cost when the provider reports
  it per call.
- **Waking a phone** (`cortex-push`, new; `docs/relay.md`, *The push sender*): a phone seals its
  push token to the push sender's key and hands it to its computers, which may then ask the sender
  to wake it with a push that carries no content. The sender is the program `cortex-push-sender`
  (feature `sender`), the one part of the SDK that calls a cloud service (Apple's and Google's push
  services); every key it holds is a secret it is given (`PUSH_SEAL_KEY_FILE` among them), which it
  only reads. A phone links the seal alone.
- **No write sandbox off a computer** (`cortex-sandbox-kit`): on a system that is neither macOS nor
  Linux (iOS, Android) a `Policy` has no `sandbox-exec`, so `sandbox()` and `compose()` are `None`
  and `unavailable()` says why; it no longer looks for `/usr/bin/sandbox-exec` there.
- **On the wire**, additive: `to_person` in `mesh.file.send` and `mesh.file.put`, the event
  `mesh.file.received`, `cost_usd` in `Usage`, the new scope params, `name` in a guest link's
  invitation and listing. A member on 3.1.0 refuses a
  file while it lends nothing, keeps a person's file in its inbox for a day and tells nothing;
  everything else is as it was.
- What an app must do: a `Usage { … }` written out field by field adds `cost_usd` (`None` when the
  engine knows no price), and a `PluginEnv { … }` adds `frame_token` (`Some` for the mesh of a
  process that runs several plugins, else `None`). A caller of `Mesh::file_send` passes
  `to_person`. A file a member sent is `<inbox>/<sha256>/<name>` now, not `<inbox>/<sha256>.<ext>`.
  An app on iOS or Android calls `identity::use_store` before its mesh starts.

## 3.1.0

- **A client can send a companion into a call** (`cortex-call`; `docs/calls.md`, *A companion*): a
  second voice and picture beside its own, shown to everyone as a sender marked `companion` with the
  participant whose client sends it. The seat's text `companion {on}` begins and ends it; binary
  `0x05` and `0x06` carry it. Nothing changes for an app that sends none, except that `senders` and
  `keyframe` to a client now say `companion` (`false` for everything there was).
- **On the wire**, additive: `companions` in `hello` and `people`, `companion` in `keyframe`. A
  computer on 3.0.0 in the same call neither hears nor sees a companion, and everything else is as
  it was. The call forwarder is unchanged.
- What an app must do: a client that reads `senders` by the participant's name keeps those marked
  `companion` apart.

## 3.0.0

A network of any size, without a server. **Every app must be updated: versions before 3 cannot talk
to this one.** A computer keeps its identity, its network and its members.

- **A computer keeps a few neighbours instead of a connection with everyone** (`cortex-mesh`;
  `docs/discovery.md`). Six, two of them always on when there are such; every other member is
  dialed when it is needed and let go two minutes after. Before, each computer held a connection with
  every member and dialed the rest.
- **An address book everyone holds.** Each computer says how it is reached and what it offers; the
  signed item goes from neighbour to neighbour. `Mesh::online`, `Mesh::contact`, `Mesh::offering`.
  `Mesh::reach_by` connects by contacts the app kept, before the membership is read.
- **News**: an app says something short to the whole network (`Mesh::publish_news`, `Host::news`).
- **Members pass packets on** for two computers that cannot reach each other, sealed between the two.
  The relay is used where no member can.
- **Steady computers are learned** from this computer's own connections and preferred. Computers the
  app marks as always on (`Mesh::set_server`, `Host::server_stands`) take up to 400 neighbours.
- **Calls go over a computer of the network** (`cortex-call`, `cortex-call-forwarder`). A member that
  is always on can hand a call's media on inside its app (`Forwarding`, `Rooms::forward`,
  `Forwarder::Member`); a computer that cannot reach it takes the next forwarder the app names and
  moves back when it can. One computer may name 1024 listeners, 256 before.
- **`mesh.peers` finds who can do something**: `offers`, `software` and `nearest` give the members that
  are there with it, each with its card. Without them it gives every member, with the cards held here
  (neighbours and apps on the same computer), no longer everyone's; `Peer::software` is always said.
- **The membership log is a set**: members that write at the same moment lose nothing, and only what
  a copy lacks travels. Logs of earlier versions are read as they are.
- **Joining reads the log in parts**, without a deadline (`cortex/pair/3`).
- **A claim asks the nearest lenders first**, 6 at a time, instead of every member at once.
- **The path `passed`**. Cards go to neighbours and to the apps on the same
  computer; `Mesh::card_of` reads another member's.
- **Breaking in the API**: `Rooms::forwarder` takes the room, the call and how many were tried, and
  `Forwarder` is an enum; `Mesh::members` returns a shared map; `Mesh::open_window` returns a
  `Window` that holds its connection; `Log`'s entries are read with `Log::entries`
  (`Mesh::read_log`); `Mesh::link`'s ports are in `Mesh::windows`; `Mesh::follow` is async;
  `Log::append` takes no addresses; `Mesh::append_addrs`, `Mesh::push_log` and `Mesh::reach_all` are
  gone.
- **On the wire**: `cortex/frame/2`, `cortex/pair/3`, `cortex/live/2`; `mesh.log.heads`,
  `mesh.log.pull`, `mesh.log.put`, `mesh.log.changed`, `mesh.near`, `mesh.news`,
  `mesh.news.compare`, `mesh.news.get`; `mesh.log.push` and `mesh.reached` are gone. The setting
  `mesh.known` takes the place of `mesh.heard`.
- What an app must do: ask `mesh.peers` for what it looks for instead of reading every card, call a member without asking first whether it is connected, ask `Mesh::online`
  whether it is there, and keep the setting `mesh.known`.

## 2.6.0

Everyone in a call sees everyone, whatever each pair of computers knows of the other or can reach.

- **Two computers in a call that never heard of each other are connected** (`cortex-call`). A
  computer now also dials the computers the forwarder lists in the call, not only those the app
  shows in it. Before, when what the app says of who is in a call was lost both ways between two
  computers, neither dialled: everyone else saw both of them, and they never saw or heard each
  other. One of the two on this version is enough.
- **A computer joins the forwarder as soon as someone is in the call on it** (`cortex-call`), not
  once it reached another computer: one that reached nobody was listed nowhere.
- **Two computers that cannot connect to each other are carried by the forwarder** (`cortex-call`,
  `cortex-call-forwarder`; `docs/calls.md`, *The carried way*). Their hellos, the check, the media
  keys and every control line go through it, sealed end to end under keys the two agree on and sign
  with their mesh keys; voice and video go through it as in a large call. They are dialled on, and
  a connection replaces it. Both computers and the forwarder must be on this version.
- **New on the forwarder's wire**: `carry {node, line}`. Earlier builds and forwarders skip it, so
  mixed versions keep working as before.
- **`Rooms::proofs` and `Rooms::proven` are told the room** (breaking for an app that has calls), so
  an app can show, and check, more than who a computer speaks for: an invitation into that call.
- What an app must do: take the room in those two methods, and redeploy its forwarder binary.
- **The voice goes before the pictures on a weak line** (`cortex-call`, `cortex-call-forwarder`;
  `docs/calls.md`, *Voice goes first*). Pictures start at 400 kbit/s and grow only while the path
  shows no waiting; they shrink as soon as something waits and stop while much does. Before, they
  started at 4.5 Mbit/s and were spared from 800 ms or 8 % loss on, when the voice was already
  seconds late. Over a path of 250 kbit/s, voice in time went from 33 % to 96 %; at 800 kbit/s, from
  61 % to 100 %.
- **The forwarder sends each computer what its own path takes**, by the same rule.
- **`pressure` carries `bitrate`**, for a client's camera and screen together. `level` stays.
- **What calling members that are away costs no longer grows with how many there are**
  (`cortex-mesh`; `docs/discovery.md`, *Members that are away*). Before, every member not connected
  was dialled every 15 s by every app. During a call (`Mesh::spare_line`) only members heard of in
  the last ten minutes are.
- **New on the wire**: `mesh.reached {}` answers `{nodes}`. A new setting, `mesh.heard`.
- What an app must do: one whose store names the mesh's settings one by one keeps `mesh.heard`; an
  app that has calls sends its pictures at `pressure.bitrate`, and redeploys its forwarder binary.
- **A borrower's person goes before background work** (`cortex-mesh`). `mesh.model.claim` carries
  `foreground`; the lender's line takes the calls a person waits for first, and after each one that
  went before a waiting background call, the oldest of those. A member on an earlier version says
  nothing and counts as background, as before; an earlier lender skips the field.
- **A person's call leaves a full own model.** `SlotsResult.in_arrival_order`: an engine that does
  not put a person's request first says so, and a person's claim then needs a free slot, or goes to
  the next computer. A model that does not say it keeps today's rule.
- **Two uses asked for in the same moment no longer share one free slot**: whether a model has
  room and the use it gives are one step.
- **Waiting claims look again when lending here is switched** (`mesh.lend`).
- **What a claim knew and why it chose**: `Placement.reason`, `waited_ms` and `candidates`
  (`Candidate`, each with its `answer`); the order is one function, `claims::order`, the line's next
  is `claims::next_turn`, and `Mesh::candidates` lists a claim's models without claiming.
- `ModelCard.prefill_tok_s` and `load_ms`, `LiveMetrics.load_ms`, `Usage.load_ms`: 0 when not
  measured.
- `Mesh::lend` answers `Result<(), &str>`: the reason when it did not lend.
- What an app must do: every field on the wire is optional and older members read and are read as
  before. An app that writes out `SlotsResult`, `Usage`, `LiveMetrics`, `ModelCard` or `Placement`
  in full adds the new fields (`SlotsResult` now has a `Default`), and an app whose engine answers
  in arrival order sets `in_arrival_order`.

## 2.5.0

- **Forwarded media that cannot be opened is asked for again** (`cortex-call`). A computer that
  gets voice or video through the forwarder under a number it cannot place sends the forwarder
  `members_again {}`; one that has no keys of the sender, or whose keys do not open it, sends the
  sender `key_again {}` on their control stream, and the sender tells `key` again. At most every
  2 s each. Each reason is logged once in a call for each number. Before, such media was passed by
  without a word: in a call of three or more, where everything goes through the forwarder, a
  computer whose keys or list went missing heard and saw nothing of one person for the rest of the
  call, while that person heard and saw it.
- **The forwarder answers `members_again {}`** (`cortex-call-forwarder`): the asking computer alone
  is sent `members`.
- Both lines are new and skipped by earlier builds and forwarders, so mixed versions keep working
  as before. What an app must do: take this version and redeploy its forwarder binary.

## 2.4.0

- **Files with an ask** (`contracts::chat`): `FileOffer {id, name, mime, size}`, carried as
  `files` on `Ask`, `TurnRecord` and `ContextLine`. An ask with files may have empty `text`.
- `chat.person.file.read` (`methods::PERSON_FILE_READ`, `FileReadParams {conversation, message,
  file, after_seq}`): the agent's app reads an offered file from the asking app, streamed as
  `FileChunk {seq, data}` (base64, `FILE_CHUNK_BYTES` = 256 KiB of bytes each) and ending with
  `FileRead {last_seq, size}`; `after_seq` resumes a broken read. Files are never sent inline, so
  no file meets the frame's size.
- `AgentInfo.files`: a host declares that its agent takes files. A host on an earlier version
  reads as false and is offered none.
- What an app must do: a host that takes files answers `files: true` in `chat.agent.list` and
  reads each offered file before its turn starts; an app that shows a person's chats and offers
  files serves `chat.person.file.read` for the files of the asks it sent. Every new field is
  optional: an app that does neither takes this version as it is.

## 2.3.0

- **Reach the members again after a wake** (`Mesh::wake`): the endpoint looks at its network again
  (`network_change`), a member's connection nothing was heard on for 10 seconds is closed, every
  member not connected is dialed, and the card goes to every connected one. Before, a computer
  that woke from sleep kept its dead connections, `dial_all` skipped their members as connected,
  and the members stayed unreachable until QUIC noticed, with requests to them timing out
  meanwhile. An app calls it when it learns of a wake or an unlocked screen.
- The mesh's 15-second round calls it by itself when the wall clock ran more than 30 seconds ahead
  of the monotonic one over a round: the computer slept, whether or not the app said so.
- Nothing changes on the wire; an app takes this version as it is.

## 2.2.0

- `chat.agent.ready {agent}` (`contracts::chat::methods::READY`): someone is about to talk to an
  agent (typing to it, a call with it starting). The host gets ready without starting a turn, so
  the message that follows does not wait on a connection to its model. An app that hosts an agent
  may serve it; an app that shows a person's chat may send it, often, and ignores a refusal from a
  host on an earlier version. The contract stays the same major: the method is new and optional.

## 2.1.1

- A member that takes a stream and never answers no longer holds this computer up. Handing it the
  card (`mesh.card.push`) or the membership log (`mesh.log.push`) now waits at most 10 seconds;
  the card is sent again on the next look, the log with the next push. Before, `Mesh::dial` did
  not return while such a member stayed silent, and the card round stopped for every other member.
  Seen: an app that asked its members for a key at start never finished starting.
- Nothing changes on the wire; an app takes this version as it is.

## 2.1.0

- **Chat with an agent another app hosts** (`contracts::chat`, feature `chat`, in `mesh`): the
  `chat.agent` service (`list`, `message.send` streamed as `TurnItem`s, `turn.read`,
  `conversation.read`, `draft.send`) and the `chat.person` service (`message.send`, an agent
  writing to a person, idempotent by `key`). A turn is keyed by `(conversation, message)`: asking
  the same key again follows or replays the turn, it never starts a second one.
- **The person a call is made for.** A call may carry `person_proof` (`PersonProof`: a
  `PersonPass` signed with the person's key for exactly this pair of computers, and that key). The
  serving mesh checks it (`cortex_mesh::person::proof_stands`) and stamps `caller.person` and
  `caller.person_key`; a caller's own word about a person is never stamped. The serving app decides
  which key it believes for an email (pin the first, follow a `KeyChain`, `chain_leads`).
- **An agent's words in a room are sealed** by the node that answered (`Mesh::seal_reply`,
  checked with `person::seal_stands`).
- **People in reports.** `Sender::person` (who is signed in on the sending app) and
  `ErrorRecord::people` (everyone signed in when it failed in the window, merged like `count`),
  from `cortex_stats_kit::people::set`, which the app calls when someone signs in or out. A new
  table, `feedback` (`FeedbackRecord`): a person's own bug, idea or question.
- **A moment instead of words.** `Ask::moment` (empty: a message): `call_started`
  (`MOMENT_CALL_STARTED`) when a person joins a voice call with the agent, which the agent answers
  with a greeting of its own, never stored as the person's words. An app that hosts an agent and
  reads no moment answers such an Ask as an empty message: read `moment` before `text`.
- **Who is asking, in more detail.** `Ask::about` (what the asking app knows about the person,
  plain text for a model) and `Ask::time_zone` (their IANA time zone), both empty when unknown.
- An app that builds `Caller` with a struct literal adds `..Default::default()`.

## 2.0.2

- A computer that lacks a member's card no longer refuses that member's calls of a service for
  peers forever. Before it refuses one, it reads the member's card from it (`mesh.card`) once and
  checks again. Seen: two computers refused every call of the people, wipe and deletion services
  from one computer, every round.
- A card that cannot be read (`mesh.card.push`) is answered with an error instead of `{}`, so the
  sender sends it again instead of believing it arrived.
- A plugin that does not say what it shares in time, or fails to, is asked again on the next card
  instead of being kept as sharing nothing until it restarts. A plugin that answers
  `unknown_method` still shares nothing.
- Nothing changes on the wire; an app takes this version as it is.

## 2.0.1

- The Keychain on macOS is always the login Keychain of the account the app runs as, found from
  the account database, never from `HOME`. An app started with another `HOME` sent `security` to
  a folder with no Keychain, and macOS asked "Keychain Not Found" for every mesh key it read or
  kept. Nothing changes on the wire or in where keys are kept; an app takes this version as it is.

## 2.0.0

- Claims are the one way a model call finds a model. `mesh.place` and `mesh.capacity` are gone,
  with `PlaceParams`, `CapacityParams` and `Capacity`. They picked a member from its card (only an
  idle one, one session per member) without asking it. An app claims each model call
  (`mesh.claim`), and the computer that owns the model decides: it grants as many slots as its
  model declares, to any number of sessions from any computer.
- A computer with no model plugin of its own no longer takes a member's whole model over. Its
  model calls claim like every other computer's.
- A claim takes every model with one of its tags, whatever its family. Before, a claim of one tag
  passed by models whose family differed from this computer's.
- `mesh.place.end {session_id}` (`PlaceEndParams`) stays: a run's end gives back what its claims
  hold and its calls stay on this computer again.
- What an app must do: stop calling `mesh.place` and `mesh.capacity` and remove them from its
  mesh plugin's command list. Peers talk to each other as before: the contract stays `mesh@1`,
  since the methods that went are called only by an app on its own mesh plugin, never between
  computers.

## 1.2.1

- Claims, placement and borrowing put this computer first in every case: a free model here (the
  app's own, the one it hands its tags to, or another app's on the same computer) takes a call
  before any other computer, whatever their sizes; the local network comes next, remote members
  last. Before, a larger model elsewhere won over a free one here, and another app's model on
  this computer ranked after every other computer. The `tier` a placement names keeps its words
  (`local`, `machine`, `lan`, `remote`). Nothing changes on the wire; an app takes this version as
  it is.

## 1.2.0

- The standard reports pipeline accepts five-minute camera quality summaries. An app can hand `camera` rows to its statistics writer. Upgrade the collector to see bitrate, resolution, frame skips and network measurements. Older collectors continue receiving the earlier tables.

## 1.1.6

- `cortex-protocol` builds on Windows again: a plugin reaches its frame over a named pipe there,
  and over a Unix socket elsewhere (`run_plugin`). The move into the SDK had kept only the Unix
  socket. Nothing changes elsewhere.

## 1.1.5

- Takes back 1.1.4: two computers in a call again send their voice and video to each other
  directly when they have a direct path. The forwarder carries a call of three computers or more,
  and a computer reached only through a relay, as in 1.1.3. Nothing changes on the wire; an app
  on 1.1.4 takes this version.

## 1.1.4

- `cortex-call`: voice and video went through the call forwarder to every computer not on this
  computer's own network. Taken back in 1.1.5.

## 1.1.3

- `cortex-mesh` no longer touches n0's public service at all. The endpoint is built from iroh's
  `Minimal` preset instead of `N0`, which also published this computer's address to n0's public
  directory and looked members up there; a member still naming n0's relay as its home pulled
  this computer onto that rate-limited relay, and calls through it stalled. Every address dialed
  (a member's kept address, an invitation, an mDNS answer) now keeps its direct addresses and only
  this computer's own relays (`own_relays_only`, replacing `without_public_relays`); with none
  left it gets them. Nothing changes on the wire. An app has nothing to do but take this version;
  a member on an older version keeps publishing to n0 until it is updated.

## 1.1.2

- The forwarder: a computer that joins, is replaced or leaves re-routes only the computers that
  named it (and itself), not the whole room, so a join in a call of hundreds costs what it
  touches.
- `cortex-mesh`: a computer takes up to 1024 one-way streams at once on a connection, as it
  already did two-way streams (QUIC's default is 100). A forwarder sends each sender's video on
  its own one-way stream, so above about 100 senders in a call the rest of the video stalled.

## 1.1.1

- The forwarder is faster, with nothing changed on the wire. A voice packet or a video frame
  takes only its sender's lock and looks nothing up: the room is locked only when a computer
  joins, leaves or names its listeners, and then works out each sender's listeners once. Computer
  ids are keys, not text, so a frame no longer copies an id per listener. A frame is read
  without first zeroing its buffer, the members line is encoded once for everyone, and lines go
  out without another copy. A room name that is not plain ASCII could panic the computer's
  connection right after it joined and leave it in the room for good; it no longer can.
- `FORWARDER_ALLOW`: an entry that is not a computer's id stops the forwarder from starting. It
  used to be ignored without a word.

## 1.1.0

- `cortex-call-forwarder` is a library: an app's forwarder binary is one line,
  `cortex_call_forwarder::main("<software>")`, which fixes the app whose calls it forwards (no
  `FORWARDER_SOFTWARE`). It serves that one app's protocol. The relay image is the app's
  deployment again; the SDK builds no image. Nothing changes on the wire.

## 1.0.0

The first version: the mesh standard every app carried as a copy, combined into one SDK.

- One copy of the protocol, the mesh contracts, the mesh core and the kits, the union of every
  app's additions (sharing, picture-model lending through declared methods, GPU and serving cards,
  `model.metrics`, `model.extract`, frame plugin retirement).
- Nothing of any app is in the SDK: software ids, app names, priorities, tags, flows, default
  relays and lent methods are each app's declarations.
- `cortex-local`: the cortex-network folder, this person's own folders on each system, and the
  registry of running apps, in one place.
- `Config.hands_over`: an app that cannot stop its own model while another serves it keeps it.
- Added on the wire (additive, still `mesh@1`): `Card.standard`, `Card.app`, `MeshStatus.handed`.
- A tag or flow missing on the wire now decodes to empty, and the receiving app applies its
  declared default (it used to decode to `coding`).
- `cortex-mesh`: the whole mesh, one copy. An app declares itself in `Config` and implements
  `Host`; an app with a frame runs `frame::main` as its mesh plugin (`docs/app.md`).
- `cortex-protocol` adds `contracts::graph` (the memory methods the mesh keeps its records
  through), `model::CATEGORY`, `model::CONTRACT`, `model::methods::LENT`, `model::topics::STATE`,
  `mesh::CATEGORY`, `mesh::CONTRACT`, `frame::STATE_ACTIVE`, `frame::transports`; it drops the
  apps' tags, pictures, default flows and the frontier prefix (`frontier::LENT` is the list).
- `cortex_stats_kit::bucket_of(ms, len)` takes the bucket length: `calls` rows stay hourly
  (`reports::ROW_BUCKET_MS`), `models` rows five-minute (`SUMMARY_MS`).
- `ui/`: the theme (`theme-cortex`) and the Settings > Mesh page (`settings-mesh`), one copy. The
  page names apps as their cards do (`Card.app`), shows `MeshStatus.handed`, groups members by
  the machine key the log declares, and switches `mesh.allow` per computer. The theme's ground
  extension is `org.cortex.ground`.
- `cortex-call`: the call engine (voice with Opus and its redundancy, video by groups of pictures
  and temporal layers, control of a shared screen, the forwarder's client, sealing and signing of
  forwarded media), moved from the first app that had calls. An app implements `Rooms` and feeds
  its clients' frames to `Seat`s (`docs/calls.md`). The bytes on the wire are unchanged; the
  names in them that were the app's (`<software>/forward/1`, the forwarder room digest, the
  signing context) come from `Config.software`.
- `cortex-call-forwarder`: the call forwarder, moved with it (`docs/relay.md`).
- An app must: depend on the SDK crates; re-export `cortex_protocol` from its own protocol crate;
  declare its tags, flows, priority, relays and lent methods; delete its copies; install the SDK as
  the npm package `@cortex/mesh-standard` in its theme and mesh settings packages, whose
  `src/index.tsx` re-exports `@cortex/mesh-standard/theme-cortex` or `/settings-mesh`.
