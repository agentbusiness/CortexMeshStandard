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

## An app without a frame

It implements `Host`: its options, its calls (`model.*`, the `frame.*` the card reads, the
`memory@1` methods the mesh keeps its records through, its shared services), its events, and
whichever of the optional hooks it serves (`amend_card`, `route`, `window_ticket`, `serve_window`,
`show_page`, `close_page`, `serve_live`, `news`, `server_stands`). It makes `Mesh::new(config, home)`, attaches its host
(`Mesh::attach`), starts the network (`Mesh::start_net`), hands its events to `Mesh::heard` and its
`mesh.*` calls to `Mesh::handle`, and calls `Mesh::stop` when it closes.

## Members in a large network

An app is connected to a few members, not to all. It asks `Mesh::online(node)` whether a member is
there and calls it with `Mesh::call_member`, which connects when there is no connection. It never
reads "connected" (`Mesh::connection`, `Mesh::connections`) as "there", and never asks every member
in turn: what everyone should know is news (`Mesh::publish_news`, at most 8 KB an item), who offers
something is `Mesh::offering`, and a member's card is `Mesh::card_of`. `Mesh::members` is shared, not
copied.
