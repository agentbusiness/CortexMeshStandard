# Cards

A card is what a member says about itself; it is sent to every connected member on change and
read again on a timer. Nothing on it is typed by hand: it is a projection of what the frame, the
plugins and the app report (`mesh::Card`).

| Field | Says |
|---|---|
| `node`, `name`, `software`, `version` | who this is, as the app declares itself |
| `standard` | the SDK version the member runs |
| `sharing_priority` | how early this app serves models on its computer (highest first) |
| `models` | the models this app lends: tags, family, size, context, slots, load, kind |
| `uses` | models this app needs but another app on its computer serves (see [handover](handover.md)) |
| `services` | the services its plugins share, method by method |
| `gpus`, `serving` | what an app that serves models reports about its GPUs and throughput |
| `plugins`, `projects`, `languages` | what the app runs and works on |

An app adds what only it knows through the mesh host's card hook; the SDK fills the rest.

A member has 10 seconds to take a card, or the membership log, handed to it. One that does not
is sent it again on the next look; a dial, the card round and the other members never wait on it
longer.
