# CortexMeshStandard

The mesh SDK: one copy of everything an app needs to join a person's mesh of computers — the
wire protocol, the shared contracts, identity and pairing, membership, capability cards, model
claims, lending and handover between apps on one computer, shared services, and the kits around
them. It is generic: it names no app, tag, flow, relay or service of anyone's software. An app
declares what it is and what it serves; the SDK carries the mechanism.

Version: see `Cargo.toml` (`[workspace.package] version`) and [CHANGELOG.md](CHANGELOG.md).
Rules for changing it: [AGENTS.md](AGENTS.md).

## Crates

| Crate | What it does |
|---|---|
| `cortex-protocol` | CPP/1 messages, codec, connection, plugin runtime; the shared contracts |
| `cortex-local` | This person's folders on a computer, the cortex-network folder, the running apps |
| `cortex-mesh` | The mesh itself; `cortex_mesh::frame` is a frame app's whole mesh plugin |
| `cortex-call` | Audio and video calls between computers of the mesh: voice, video, control of a shared screen, the forwarder's client |
| `cortex-call-forwarder` | The call forwarder (a program), and the relay image it runs in |
| `cortex-service-kit` | Calling a shared service |
| `cortex-stats-kit` | An app's errors, calls and model calls, recorded and delivered to a collector |
| `cortex-model-kit` | Model output parsing and chat templating for model plugins |
| `cortex-sandbox-kit` | The write sandbox commands run in |
| `cortex-shared-models` | The models folder every app on a computer shares |

| UI (`ui/`) | What it is |
|---|---|
| `theme-cortex` | The theme every app's window uses: tokens, faces, styles, editor and terminal themes |
| `settings-mesh` | The Settings > Mesh page |

## Using it

Depend on the crates you need (today by path; a git tag once the repository is published):

```toml
cortex-protocol = { path = "../CortexMeshStandard/crates/protocol", features = ["mesh"] }
cortex-mesh = { path = "../CortexMeshStandard/crates/mesh" }
```

Then declare the app (`cortex_mesh::Config`) and, without a frame, implement `cortex_mesh::Host`:
[docs/app.md](docs/app.md). A frame app's theme and mesh settings packages install the SDK's npm
package `@cortex/mesh-standard` (this repository, by the same tag) and re-export its page (each
package's README says how).

## How it works

- [The wire](docs/protocol.md): messages, connections, contracts and their versions
- [Identity, pairing and membership](docs/discovery.md)
- [Cards](docs/cards.md)
- [Claims, lending and placement](docs/claims.md)
- [Handover between apps on one computer](docs/handover.md)
- [Shared services](docs/services.md)
- [Calls](docs/calls.md)
- [The relay and the call forwarder](docs/relay.md)

## Building

```bash
cargo build --workspace --all-features
```

```bash
cargo clippy --workspace --all-features
```
