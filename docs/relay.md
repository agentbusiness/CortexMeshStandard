# The relay and the call forwarder

Computers of a mesh talk to each other directly whenever they can. When they cannot (an office
firewall, a mobile or hotel network), everything between them goes through a relay: iroh's own
relay server (`iroh-relay`), at the version of `iroh` the SDK's `Cargo.lock` names, so the relay and
the apps speak the same protocol. A relay carries traffic that is already encrypted end to end
between the two computers; it holds no key that reads it. Which relays an app uses is the app's
declaration (`Config::relays`); the SDK names none and runs none.

## The forwarder

A computer sends its voice and video once to the call forwarder, over its own direct UDP path,
and the forwarder hands them to the others (`docs/calls.md`). It is used for every computer that
is not on the sender's own network, whatever the path between them: a relay carries everything
over its TCP connection, and a hole-punched path between two homes or offices crosses their
routers with nothing to absorb loss. In a call of three computers or more it is used for all of
them, so that each computer sends one copy. Only two computers on the same network in a small
call send to each other directly. A computer that cannot reach the forwarder, or an app that
declares none, sends directly.

It is `crates/call-forwarder` (`cortex-call-forwarder`), a library that takes its lines and its
video line from `cortex-call`. An app that runs a forwarder builds its own binary of one line,
which fixes the app it forwards for:

```rust
fn main() {
    cortex_call_forwarder::main("<software>"); // the app's `Config::software`
}
```

It serves that app's protocol, `<software>/forward/1`, and nothing else. Computers know it by the
public half of its key and find it through the relay beside it; from there they reach its UDP
port directly whenever they can. How it is packed and deployed (usually in one image with the
relay) is the app's.

Its other settings come from the environment:

| Variable | Meaning |
|---|---|
| `FORWARDER_SECRET` | its key, 64 hex digits (needed) |
| `FORWARDER_PORT` | its UDP port; 7843 |
| `FORWARDER_RELAY` | the relay computers find it through, by URL |
| `FORWARDER_ALLOW` | the ids of the only computers it serves, with commas between them; empty: any; an id that is not one stops it from starting |

- **It cannot listen in.** Each computer seals its voice and video under a key it makes for the
  call and tells only the other computers in the call, on the checked connections between them.
  The forwarder never has a key.
- **It cannot put words in anyone's mouth.** Every packet and frame is signed with a second key
  of that computer for the call; the others check each one. Whatever the forwarder, or anyone
  else, changed or made up is passed by.
- **It knows no rooms and no participants.** A call's room on the forwarder is named by a digest
  only the computers of the room's members can work out. It sees which computers are connected to
  it, and how much they send.
- **Nothing is limited** but what protects a listener: a computer whose path already has voice
  waiting is not sent more voice, and one that cannot take the video is sent fewer layers. A key
  frame always goes ahead of what is left of the old group, and the old stream is dropped even
  mid-frame; when a group breaks on its way to a computer the sender is asked for a key frame
  (`keyframe {place, kind}` on its control stream, spaced out 1 s doubling to 8 s while that
  computer keeps falling behind).

An app names the forwarder its calls use (`Rooms::forwarder`): its id and the relay it is found
through. An app with none keeps its calls between its computers.

In its log: each computer that joins or leaves a call's forwarding, by the first characters of
its id and of the room's digest.
