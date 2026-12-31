# How an app joins the mesh

An app gives `cortex-mesh` two things: what it is (`cortex_mesh::Config`) and what only it can do
(`cortex_mesh::Host`). Everything else is the SDK's.

## What the app declares

| `Config` field | What it is |
|---|---|
| `software` | The app's software id: on its card, in its file in the apps folder, in the membership |
| `app` | The app's name for people; its key is the Keychain item `<app> mesh identity` |
| `version` | The version its card says (with a frame, also its mesh plugin's) |
| `sharing_priority` | How early it serves models on its computer; the highest first |
| `hands_over` | Whether it gives its own model up to an app of a higher priority on its computer that serves the same tags (an app that cannot stop its model says false) |
| `default_tag` | What an empty tag on the wire means for it |
| `relays` | The relays it uses when the person's options name none |
| `lends` | What it lends besides its model: methods, the params of them that name files, and which values are its own keys |

## An app with a frame

Its mesh plugin is one line:

```rust
fn main() {
    cortex_mesh::frame::main(config(), env!("CARGO_PKG_NAME"), Some(amend));
}
```

`amend` adds what only the app knows to this computer's card after the mesh built it (its own
serving figures, its containers, its agents' limit). The frame host answers everything else: calls
go to the frame, a member's model is served as a client of the frame, a member's window reaches the
frame's port, and pages open in the frame's window.

What the app serves in its mesh plugin itself goes to `cortex_mesh::frame::main_with` as an
`Extra`: methods of the `mesh` category it answers (`methods`, `call`), the mesh's events it acts on
(`topics`, `event`, told after they are published), and methods of its own that a member that may
work here calls on this computer as its window would (`serve_members`, exact names). `main` is
`main_with` with nothing extra. A process that runs several plugins (a phone's) runs the mesh as
one of its tasks with `frame::serve_with(config, plugin, amend, extra, env, stream)`: the
`PluginEnv` (with the frame's token, `frame_token`) and the frame connection come from the caller,
nothing from the process's environment. On a phone the app first gives the mesh its secret store
(`identity::use_store`): the mesh's keys are kept there, never in a file.

## An app without a frame

It implements `Host`: its options, its calls (`model.*`, the `frame.*` the card reads, the
`memory@1` methods the mesh keeps its records through, its shared services), its events, and
whichever of the optional hooks it serves (`amend_card`, `route`, `window_ticket`, `serve_window`,
`show_page`, `close_page`, `serve_live`, `news`, `server_stands`, `serves_members`). It makes `Mesh::new(config, home)`, attaches its host
(`Mesh::attach`), starts the network (`Mesh::start_net`), hands its events to `Mesh::heard` and its
`mesh.*` calls to `Mesh::handle`, and calls `Mesh::stop` when it closes.

## Members in a large network

An app is connected to a few members, not to all. It asks `Mesh::online(node)` whether a member is
there and calls it with `Mesh::call_member`, which connects when there is no connection. It never
reads "connected" (`Mesh::connection`, `Mesh::connections`) as "there", and never asks every member
in turn: what everyone should know is news (`Mesh::publish_news`, at most 8 KB an item), who offers
something is `Mesh::offering`, and a member's card is `Mesh::card_of`. `Mesh::members` is shared, not
copied.

## Files a member sends

`mesh.file.send {member, path}` sends one file as a stream, any size; it keeps its own name
(`<sha256>/<name>`). A file for a call there (a lent job's input) lands in the member's
`mesh/inbox/` and goes a day later. With `to_person` it is for the person at the member: it lands
in `mesh/received/`, stays until the app moves it, and the member's mesh publishes
`mesh.file.received {member, member_name, name, path, bytes}` for its app to show. A member takes
files while it lends, and from a member that may work on it at any time.
