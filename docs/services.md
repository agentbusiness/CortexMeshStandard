# Shared services

A plugin shares a service by declaring it (`<category>.shares`, `service::Share`): its methods,
each with a verb (`read`, `list`, `get`, `edit`, `run`) and an audience (`apps` on the mesh, or
`peers` that share the same service). Sharing is always on; there is nothing to set.

- A member's call is taken when its method is declared and its verb is allowed for where the
  member is: `read` from anywhere; `edit` and `run` only from an app on this computer, or on a
  scope the person shared with that member explicitly, by its role there.
- A scope is the one thing a call is about, named by a param of `service::SCOPE_PARAMS`:
  `preview_id` (`preview:<id>`), `mockup_id` (`board:`), `pictures_id` (`pictures:`), `render_id`
  (`render:`), `document_id` (`document:`), `part_id` (`part:`), `session_id` (`session:`); the
  first found counts. Shares and guest links name scopes; a guest's page is read with the scope's
  param and `path` from the method ending `.page.read` that its link names. A guest's calls carry
  `caller {app: guest, node: guest:<link key, 12 characters>, name: the link's name or Guest}`.
- The mesh stamps who asked into the params as `caller`.
- `cortex-service-kit` is the caller's side: find the provider, `run` or `read`, and the text a
  model reads from the answer.
- Events of shared services reach the apps that call them through `mesh.events`.

## Chat with an agent (`chat.agent`, `chat.person`)

An app that hosts an agent shares `chat.agent` (audience `apps`); an app that shows a person's
chats shares `chat.person`. The contract is `cortex_protocol::contracts::chat`.

- **Asking.** `chat.agent.message.send` takes an `Ask` (`agent`, `conversation` = `person:<email>`
  or `room:<id>`, `message`, `text`, and for a room `room` and `context`). The answer streams as
  `TurnItem`s: `accepted` (the node that holds the turn), then any of `status`, `delta`, `reply`,
  `draft`, `answer`, and last `done` or `failed`. A Cancel frame stops the turn.
- **Once.** A turn is keyed by `(conversation, message)`. The same key asked again, on the same
  node or another that hosts the same agent, follows the turn that runs (`accepted` names its
  node) or replays the one that ended; it never starts a second. `chat.agent.turn.read {after}`
  reads a turn from an offset after a broken stream.
- **Filling in.** `chat.agent.conversation.read {after}` gives a conversation's turns after a
  moment, so every computer that shows a person's chat shows all of it.
- **Filing.** `chat.agent.draft.send` files a draft the agent proposed, as the person who
  confirmed it.
- **Getting ready.** `chat.agent.ready {agent}` says someone is about to talk to the agent (typing
  to it, a call with it starting). No turn starts and nothing is answered: the host gets ready, so
  the message that follows is not held up by a connection to its model. It is cheap and safe to
  send often; an agent that does not know it refuses it, and the sender ignores the refusal.
- **Files.** An `Ask` may carry `files` (`FileOffer`: `id`, `name`, `mime`, `size`), and then its
  `text` may be empty. Files go by reference, never inline: the agent's app reads each from the
  asking app with `chat.person.file.read {conversation, message, file, after_seq}`, streamed as
  `FileChunk {seq, data}` (base64 of at most `FILE_CHUNK_BYTES`, 256 KiB, each; `seq` counts from
  1) and ending with `FileRead {last_seq, size}`. There is no limit on a file's size; a broken
  read resumes with the last `seq` held as `after_seq`. The asking app serves only a file an ask
  it sent named, and only to a member that offers `chat.agent`. A host says it takes files with
  `AgentInfo.files`; a host on an earlier version says nothing, reads as false and is offered
  none. `TurnRecord.files` and `ContextLine.files` name the files a line came with.
- **Later.** `chat.agent` hosts write to a person with `chat.person.message.send` (idempotent by
  `key`) on a computer that is a home of that person.
- **The person.** A call made for a person carries `person_proof`. The serving mesh checks the
  pass against the connection it came on and stamps `caller.person` and `caller.person_key`; the
  app pins the first key it sees for an email and believes a new one only through a `KeyChain`
  (`cortex_mesh::person::chain_leads`) or its own person's word.
- **Rooms.** The answering node seals the agent's words (`Mesh::seal_reply`); any member checks the
  seal (`person::seal_stands`) before showing a message as the agent's.
