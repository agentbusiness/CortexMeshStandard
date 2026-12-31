# The relay, the call forwarder and the push sender

Computers of a mesh talk to each other directly whenever they can. When they cannot (an office
firewall, a mobile or hotel network), a neighbour of both passes their packets on
([discovery](discovery.md), *The way to a member*), and where there is none they go through a relay: iroh's own
relay server (`iroh-relay`), at the version of `iroh` the SDK's `Cargo.lock` names, so the relay and
the apps speak the same protocol. A relay carries traffic that is already encrypted end to end
between the two computers; it holds no key that reads it. Which relays an app uses is the app's
declaration (`Config::relays`); the SDK names none and runs none.

## The forwarder

In a call every computer normally sends its voice and video to every other one. That stops
working in two cases: a call of three computers or more, where each computer would send a copy to
every other one, and two computers whose only path to each other is a relay, where everything
travels over the relay's TCP connection. The call forwarder is for both: a computer sends its
voice and video to it once, over its own direct UDP path, and the forwarder hands them to the
others (`docs/calls.md`).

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
  call and tells only the other computers in the call, on the checked connections between them (or
  sealed between the two, where it carries them).
  The forwarder never has a key.
- **It cannot put words in anyone's mouth.** Every packet and frame is signed with a second key
  of that computer for the call; the others check each one. Whatever the forwarder, or anyone
  else, changed or made up is passed by.
- **It carries what two computers have to say when they cannot connect to each other**
  (`docs/calls.md`, *The carried way*), sealed between the two under keys signed with their mesh
  keys: it hands a line only to a computer in the same call, with the sender as its own connection
  authenticated it.
- **It knows no rooms and no participants.** A call's room on the forwarder is named by a digest
  only the computers of the room's members can work out. It sees which computers are connected to
  it, and how much they send.
- **Nothing is limited** but what protects a listener: a computer whose path already has voice
  waiting is not sent more voice. What a computer is sent of everyone's pictures follows what its
  own path takes, by the same rule as in the app (`docs/calls.md`, *Voice goes first*): the highest
  temporal layer that fits, and no pictures at all while much waits on its path. Its
  senders are asked for a key frame when pictures go again. A key
  frame always goes ahead of what is left of the old group, and the old stream is dropped even
  mid-frame; when a group breaks on its way to a computer the sender is asked for a key frame
  (`keyframe {place, kind}` on its control stream, spaced out 1 s doubling to 8 s while that
  computer keeps falling behind).
- **A computer that lost track is told again.** One that gets media under a number it cannot
  place asks `members_again {}`, and it alone is told who is in the call (`members`).

An app names the forwarder its calls use (`Rooms::forwarder`): a program, by its id and the relay it
is found through, or a member of the mesh. An app with none keeps its calls between its computers.

**A member as the forwarder.** An app that runs on a computer that is always on can forward there
itself: it keeps one `cortex_call_forwarder::Forwarding` and gives it each connection
`Rooms::forward` is handed. It is the same forwarder, with no program, port or key of its own: the
mesh lets in its members only, over their live connections. Which computer forwards a call is the
app's to choose, and to tell every computer of the call.

In its log: each computer that joins or leaves a call's forwarding, by the first characters of
its id and of the room's digest.

## The push sender

A phone's app is stopped soon after it is left, and then no computer of the mesh can reach it. The
push sender wakes it: a computer that holds the phone's sealed token asks the sender, and the sender
asks Apple's push service (an iPhone) or Google's (Firebase Cloud Messaging, Android) to wake that
phone. The push carries no content: Apple and Google see only that an app woke a phone, and the
phone then asks its computers what to show.

It is `crates/push` (`cortex-push`). The library is the seal, all a phone links; the program
`cortex-push-sender` (feature `sender`) is the one part of the SDK that calls a cloud service. One
sender serves the phones of every app that seals to its key; where it runs, and the proxy in front
of it that ends TLS, are the app's.

- **A sealed token is the right to wake one phone, and nothing more.** The phone seals its push
  token, its app's id there and its push environment (`cortex_push::Token`) to the sender's public
  key and hands the sealed bytes to its computers; no computer sees the token. The seal, version 1:
  `[1][ephemeral X25519 public key, 32][nonce, 12][ChaCha20-Poly1305 ciphertext and tag]`, its key
  HKDF-SHA256 of the X25519 secret with the salt `ephemeral public key ‖ sender's public key` and
  the info `cortex-push/1`, which is the associated data too.
- **Its key** is `GET /push/v1/key` → `{"key": "<base64>"}`, never cached.
- **A wake** is `POST /push/v1/wake` `{"sealed": "<base64>"}`, answered 202 (sent); 429 (held
  back: five wakes a minute per token, or Apple or Google holds back; `Retry-After`); 410 (the
  token can no longer wake the phone: sealed to a key the sender no longer holds, or Apple or Google
  says it is gone; the computer drops it and the phone gives a new one); 503 (no key here for that
  platform); 502 (Apple or Google refused, or did not answer); 400 (not a wake).
- **An iPhone** is sent an alert that names the key `WAKE` (`cortex_push::ALERT_KEY`) of the app's
  `Localizable.strings` and carries no words, marked for the app's notification extension
  (`mutable-content`); an Android phone a data message of high priority, for the app's package only.
- **It keeps no records.** It forwards and forgets: the wake counts are held in memory for a minute,
  by a digest of the token, and its log never holds a token.

Its settings come from the environment; every key is a secret the place it runs keeps for it
(mounted as a file), and the sender only reads it:

| Variable | Meaning |
|---|---|
| `PUSH_SEAL_KEY_FILE` | its seal key, base64 of 32 random bytes (`head -c 32 /dev/urandom \| base64`), needed; a new key makes every phone seal its token again |
| `APNS_KEY_FILE`, `APNS_KEY_ID`, `APNS_TEAM_ID` | Apple's push key (the `.p8` file), its id and the developer team's id, all three or none |
| `FCM_CREDENTIALS_FILE` | the Firebase project's service account key (its JSON file) |
| `PUSH_PORT` | its plain HTTP port, for the proxy in front; 7844 |

At least one platform is given. Apple is shown a token signed with the push key (ES256) over
HTTP/2, made again every 40 minutes; Google one it gives for a token signed with the service
account (RS256), kept until five minutes before it ends.
