# CortexMeshStandard: rules for anyone changing this SDK

This repository is the mesh standard: the one copy of everything apps need to join this person's
mesh of computers. Apps depend on it; nothing here is copied into an app. Read this whole file
before any change. Every rule is a hard rule: a change that breaks one is not merged.

## What this SDK is

| Crate | The one thing it does |
|---|---|
| `cortex-protocol` | The wire (CPP/1 envelopes, codec, connection), the plugin runtime, and the shared contracts: `frame`, `lifecycle`, `records`, `mesh`, `model`, `service`, `frontier`, `graph`, `reports`, `sandbox` |
| `cortex-local` | One computer as this person has it: what is theirs alone, the cortex-network folder, the apps running there |
| `cortex-mesh` | The mesh: identity, pairing, membership, cards, claims, lending, handover, placement, shared services, connections; `frame` is an app's whole mesh plugin |
| `cortex-call` | A call's media between computers: hubs, seats, voice, video, control of a shared screen, the forwarder's client and its lines |
| `cortex-call-forwarder` | The call forwarder; an app's forwarder binary calls its `main` with the app's software id |
| `cortex-service-kit` | The caller's side of a shared service |
| `cortex-stats-kit` | Recording an app's errors, calls and model calls, and delivering them to a collector |
| `cortex-model-kit` | Engine-neutral model output parsing and chat templating |
| `cortex-sandbox-kit` | The write sandbox commands run in |
| `cortex-shared-models` | The models folder every app on a computer shares |
| `cortex-push` | The sealed push token, and the push sender (feature `sender`) |
| `ui/theme-cortex` | The design tokens and styles every app's window uses |
| `ui/settings-mesh` | The Settings > Mesh page |

## Laws

1. **Nothing of any app is in here.** No app name, software id, tag, flow, service name of an app,
   home folder, repository, priority or list of members. The SDK carries the mechanism; an app
   declares what it is (`cortex_mesh::Config`) and what it serves. A name in a doc comment counts:
   write "an app", "the app's declared tag", never a product name. Example values in docs are
   neutral (`"example"`, `"<tag>"`).
2. **One owner per job.** Each job has exactly one module, and only that module does it. Before
   adding a function, search the workspace for one that does the job; extend it instead. Two
   functions that do the same thing under different names, an alias constant (`pub const A = B`),
   a wrapper that only renames, or a second copy of a path, a format or a rule are defects.
   Re-exports exist only to give a type its public home (`pub use` from the owning module).
3. **Nothing is recognised by guessing.** No name matching, no heuristics, no regular expressions,
   no prefixes or suffixes deciding what a thing is or whose it is. A thing is what it declares
   in a fixed field or a fixed file, or what a person set. What is not declared is not there.
4. **The wire is versioned.** Within a contract's major (`mesh@1`, `model@1`, …) a change is
   additive only: new optional fields with `#[serde(default)]`, new methods. Renaming, removing or
   changing the meaning of a field is a new major and a major SDK version. A missing field never
   decodes to an app's value; it decodes to empty, and the receiving app applies its own
   declaration.
5. **Least cost.** Pick the lowest time and memory the job allows and say why in one line when it
   is not obvious: a map or set for lookups that repeat, never a scan inside a loop over the same
   data; borrow before cloning; stream instead of collecting; no allocation in a hot path that a
   slice or an iterator avoids. No work is repeated that a value already computed holds. Bounded
   queues and caches only.
6. **Simple.** The smallest design that does the job. No trait, generic, feature or crate for one
   caller. No configuration for what has one right value. No dead code, no commented-out code, no
   `#[allow(dead_code)]`, no TODO.
7. **Secrets live in the Keychain or the Secret Service**, never in a file, a log or the graph.
8. **Local only.** Nothing here calls a cloud service, except the push sender's program
   (`cortex-push-sender`), which calls Apple's and Google's push services; nothing else does.
   Relays are what the app declares.
9. **No tests, harnesses or check scripts in this repository.** A crate is exercised for real
   through an app's plugin `probe`; a change is checked by building every app on it and using it.
10. **No locks held across an `.await`; no sleeps as waits.** Wait on the event, a channel or a
    `Notify`.

## How code is written here

- Every module starts with a `//!` paragraph: what it owns, in plain words. Every public item has
  a `///` line. Comments say why, not what.
- Errors say what went wrong and what to do. No `unwrap()` or `expect()` outside a startup that
  cannot continue; no panics on input from the wire.
- `cargo build --workspace --all-features` and `cargo clippy --workspace --all-features` are clean:
  no warnings.
- Formatting: `rustfmt` with the repository's settings.
- A dependency is added to `[workspace.dependencies]` once; crates take it from there.

## Versions

- One version for the whole SDK, in `Cargo.toml` `[workspace.package]`: `MAJOR.MINOR.PATCH`, each
  0 to 99. A fix is a patch; an additive change is a minor; anything a peer on the previous
  version cannot read is a major and a new contract major.
- A release is a git tag `vMAJOR.MINOR.PATCH` and an entry in `CHANGELOG.md` saying what changed
  for an app and what an app must do.
- A member says the SDK version it runs on its card (`mesh::Card::standard`).

## How an app uses it

- It depends on the crates it needs; it keeps none of their code.
- Its theme and mesh settings UI packages keep only their `package.json`, `tsconfig.json` and
  `vite.config.mjs` (they name the app's own `@cortex/sdk`) and install `@cortex/mesh-standard`
  (this repository's `package.json`, by the same tag); their `src/index.tsx` re-exports its page,
  and `.npmrc` says `install-links=true` so it is a copy, never a link. The UI reads only declared fields: a card's `app`, `serving`, the log's
  machine key; never a software id it knows.
- Its own protocol crate re-exports `cortex_protocol` and adds only its own contracts. An app
  contract that needs a shared type uses the SDK's; it never defines it again.
- It hands `cortex_mesh` its declarations once at start (`cortex_mesh::Config`) and implements
  `cortex_mesh::Host` for what only it can do.
- What an app needs that is not here is either the app's own (it stays in the app) or a change to
  this SDK made in this repository first, then taken by every app.

## Changing the SDK

1. Make the change here, following the laws above.
2. Update the docs in `docs/` that describe what changed, and `CHANGELOG.md`.
3. Raise the version.
4. Build every app on it (`cargo build` of each workspace that depends on it).
5. Only the owner commits, tags and pushes.

## Committing and pushing

- Every commit and tag is made as `agentbusiness <businessagent@agentmail.to>`, this repository's
  local `user.name` and `user.email`. Set them with `git config --local` if they are missing.
- Push to `origin` as it is: `git@github-cortexmeshstandard:agentbusiness/CortexMeshStandard.git`,
  the SSH host alias that uses this repository's deploy key. Never change the remote, the key or
  the credentials to push.
- A commit message, tag or pull request never names a co-author: no `Co-Authored-By` line, no
  "Generated with" line, no attribution to a tool or an assistant. This is strictly forbidden.
