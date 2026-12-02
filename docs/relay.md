# The relay and the call forwarder

Computers of a mesh talk to each other directly whenever they can. When they cannot (an office
firewall, a mobile or hotel network), everything between them goes through a relay. A relay
carries traffic that is already encrypted end to end between the two computers; it holds no key
that reads it. Which relays an app uses is the app's declaration (`Config`); the SDK names none.

## The image

`crates/call-forwarder/docker/` builds one image that holds the relay and the call forwarder
(*The forwarder* below), which runs beside it when it is given a key. One script builds it for
linux/amd64 from the SDK's root, with the relay's version read from the SDK's `Cargo.lock`, tags
it with that version and `latest`, and with `--push` uploads it (`docker login` first) to the
repository it is given:

```bash
crates/call-forwarder/build-image.sh <user>/<name> --push
```

On a Mac with Apple silicon the build runs emulated and takes a while: both programs are compiled
inside the image.

The relay is the connection library's own relay server (`iroh-relay`), built from the release
named by `IROH_RELAY_VERSION`. That version is the `iroh-relay` version in the SDK's `Cargo.lock`;
when the SDK moves to a newer `iroh`, the image is built again. No rate limit is configured: it
forwards as fast as its host does.

The relay needs a public name (a DNS record pointing at it) and these ports reachable from the
internet:

| Port | For |
|---|---|
| 443/tcp | the relay itself (HTTPS, upgraded to a WebSocket) |
| 80/tcp | the certificate's challenge and the captive-portal check |
| 7842/udp | address discovery: lets two computers find a direct path more often |
| 7843/udp | the call forwarder, when it runs |

9090/tcp serves metrics and is for the cluster only. `GET /healthz` answers when it runs.

### Configuration

Everything is set through the environment (`docker/entrypoint.sh` writes the relay's
configuration from it):

| Variable | Meaning |
|---|---|
| `RELAY_TLS` | `letsencrypt` (default), `manual` or `off` |
| `RELAY_HOSTNAME` | the relay's public name; needed unless `RELAY_TLS=off` |
| `RELAY_CONTACT` | an email address for the certificate (`letsencrypt`) |
| `RELAY_CERT`, `RELAY_KEY` | certificate and private key files, PEM (`manual`); default `/run/secrets/relay_cert` and `/run/secrets/relay_key` |
| `RELAY_HTTP_PORT`, `RELAY_HTTPS_PORT`, `RELAY_QUIC_PORT`, `RELAY_METRICS_PORT` | 80, 443, 7842, 9090 |
| `RELAY_ALLOW` | the ids of the only computers that may use the relay, with commas between them; empty: any computer may |
| `RELAY_CONFIG` | a configuration file of your own, used as it is |
| `FORWARDER_SECRET` | the call forwarder's key, 64 hex digits; empty: the relay alone |
| `FORWARDER_SOFTWARE` | the software ids of the apps whose calls the forwarder carries (`Config::software`), with commas between them; needed with `FORWARDER_SECRET` |
| `FORWARDER_PORT` | the forwarder's UDP port; 7843 |
| `FORWARDER_RELAY` | the relay computers find the forwarder through; default this relay, `https://RELAY_HOSTNAME` |
| `FORWARDER_ALLOW` | the ids of the only computers the forwarder serves; default `RELAY_ALLOW` |

- **`letsencrypt`**: the relay gets and renews its own certificate. Ports 80 and 443 must reach
  the container directly (no proxy that ends TLS in front), and `/var/lib/relay/certs` should be
  a volume so the certificate survives a restart.
- **`manual`**: the cluster supplies the certificate (a secret) and renews it; the container is
  restarted to read a new one.
- **`off`**: an ingress or load balancer ends TLS in front and passes WebSocket upgrades through
  to port 80. Address discovery is off in this mode, so fewer pairs of computers find a direct
  path; prefer one of the other two.

### Examples

One host, with the file that holds everything (`docker/compose.yaml`: the ports published on the
host itself, the certificate kept in a volume, room for many connections):

```bash
RELAY_IMAGE=<user>/<name>:latest RELAY_HOSTNAME=relay.example.com RELAY_CONTACT=admin@example.com \
  docker compose -f crates/call-forwarder/docker/compose.yaml up -d
```

The same by hand, on the host's own network, so the relay and the forwarder see each computer's
own address:

```bash
docker run -d --name relay --restart unless-stopped --network host \
  --ulimit nofile=65536:65536 \
  -v relay-certs:/var/lib/relay/certs \
  --env-file forwarder.env \
  -e RELAY_HOSTNAME=relay.example.com -e RELAY_CONTACT=admin@example.com \
  <user>/<name>:latest
```

`forwarder.env` holds `FORWARDER_SECRET=...` and `FORWARDER_SOFTWARE=...`; leave `--env-file`
out to run the relay alone.

Behind a proxy that ends TLS (`RELAY_TLS=off`) the relay keeps no certificate, so it cannot tell
a computer its own public address (that is the UDP port 7842). Computers then find a direct path
to each other less often and more traffic travels through the relay. The proxy must pass
WebSocket upgrades through and must not limit how long a connection stays open or how much it
carries.

Check it: `curl https://relay.example.com/healthz`.

**Before it starts:** the relay's name must be a DNS record pointing straight at the host, and
the host's firewall must let 80/tcp, 443/tcp and 7842/udp in, and 7843/udp for the call
forwarder. The certificate is asked for on the first start and renewed by the relay itself.

**Nothing is limited.** The relay is started with no rate limit and no cap on what it carries.
One relay serves a whole mesh; for people far apart, run one per region and give the apps all of
their addresses: each computer settles on the nearest.

### Who may use it

Out of the box the relay accepts any computer that speaks the protocol; it forwards only between
two computers that already hold each other's keys, and cannot read what it forwards. With
`RELAY_ALLOW` it serves only the computers named. The list is read when the relay starts: after a
computer joins, start the relay again with the new list.

## The forwarder

In a call every computer normally sends its voice and video to every other one. That stops
working in two cases: a call of three computers or more, where each computer would send a copy to
every other one, and two computers whose only path to each other is a relay, where everything
travels over the relay's TCP connection. The call forwarder is for both: a computer sends its
voice and video to it once, over its own direct UDP path, and the forwarder hands them to the
others (`docs/calls.md`).

It is `crates/call-forwarder` (`cortex-call-forwarder`), a program of its own that takes its
lines and its video line from `cortex-call`, and runs beside the relay when `FORWARDER_SECRET` is
set. Computers know it by the public half of that key and find it through the relay beside it;
from there they reach its UDP port directly whenever they can. It serves one protocol per app it
carries, `<software>/forward/1` for each id in `FORWARDER_SOFTWARE`, and refuses to start without
one.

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
- `FORWARDER_ALLOW` (by default the relay's `RELAY_ALLOW`) names the only computers it serves.

An app names the forwarder its calls use (`Rooms::forwarder`): its id and the relay it is found
through. An app with none keeps its calls between its computers.

In its log: each computer that joins or leaves a call's forwarding, by the first characters of
its id and of the room's digest.
