# The wire

Everything on the mesh, and between a frame and its plugins, is the Cortex Plugin Protocol
(`CPP/1`, `cortex_protocol`).

## Messages

A message is one JSON object, framed by a 4-byte big-endian length (`codec`). Its kinds
(`envelope::Message`):

| Kind | Carries |
|---|---|
| `Req` | `id`, `method` (`<category>.<verb>`), `params` |
| `Item` | `id`, one streamed item of a running request |
| `Res` | `id`, the final result or an `RpcError {code, message, data}` |
| `Evt` | `topic`, `data` — an event, no answer |
| `Cancel` | `id` — the caller gave up; the callee stops and answers `cancelled` |

Error codes are fixed (`envelope::codes`): a code says what the caller can do (retry, give up,
ask again later), the message says what went wrong for a person.

## Connections

`conn::Connection` is one bidirectional link: it sends requests and matches answers by `id`, streams
items (`CallStream`), routes incoming requests to a `Handler` and events to subscribers. A plugin
runs inside `plugin::run_plugin`: it says hello (`lifecycle::Hello`: name, version, category,
contract, what it provides and subscribes to), then serves. `run_plugin` reads its environment
(`PluginEnv::from_env`) and connects to the frame's socket; `plugin::run_plugin_with` takes both
from its caller (a `PluginEnv` and any stream), so one process can run several plugins, each as a
task on a connection of its own. The frame's token reaches the one plugin it lets connect as a
client, its mesh, as `PluginEnv::frame_token` (`CORTEX_FRAME_TOKEN` for a plugin started as a
program; given in-process otherwise).

Between members a QUIC connection (iroh, TLS 1.3 end to end) carries the same messages: every
request is its own bidirectional stream on the ALPN `cortex/frame/2` (see [discovery](discovery.md)).

## Contracts

A contract is `<category>@<major>` (`mesh@1`, `model@1`, `service@1`, …). Within a major a change is
additive: new optional fields with `#[serde(default)]`, new methods. A missing field decodes to
empty — never to some app's value; the receiving app applies its own declaration (its default tag,
its default flow). Anything else is a new major.

The SDK holds the contracts every app on the mesh speaks: `frame`, `lifecycle`, `records` (the
frame's interface), `mesh`, `model`, `service`, `frontier`, `graph`, `reports`, `sandbox`. An app's own
contracts live in the app and re-export these.

The `reports` contract accepts five-minute `camera` summaries. They group frame counts, quality changes, payload bytes and observed stream time by direction, resolution, codec, limiting factor and link. Target bitrate, latency and loss carry their denominators. The sender envelope identifies the computer. Samples, call identities and media stay with the app. A collector on the previous standard can still accept the other tables.
