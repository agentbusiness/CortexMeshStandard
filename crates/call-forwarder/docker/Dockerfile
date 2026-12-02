# =============================================================================
# One image that runs a relay and, beside it, the call forwarder (the SDK's
# `docs/relay.md`).
#
#   crates/call-forwarder/build-image.sh <repository> [--push]
#
# builds it for linux/amd64 with the right version and uploads it; by hand,
# from the SDK's root:
#
#   docker build -f crates/call-forwarder/docker/Dockerfile \
#     --build-context workspace=. -t <repository> crates/call-forwarder/docker
#
# The relay is iroh's own relay server, built from the crates.io release named
# by IROH_RELAY_VERSION, which must be the `iroh-relay` version in the SDK's
# Cargo.lock: the relay and the computers that use it speak the same protocol
# version. A relay carries only traffic that is already encrypted end to end
# between two computers; it holds no key that reads it.
#
# The call forwarder is the SDK's `crates/call-forwarder`, built from the
# `workspace` build context (the SDK's root). It runs when FORWARDER_SECRET is
# set. It carries calls' voice and video sealed and signed by the computers in
# the call, and holds no key that opens them either.
#
# No rate limit is configured: both forward as fast as their host does.
# =============================================================================

ARG IROH_RELAY_VERSION=1.5.0

FROM rust:1-bookworm AS builder
ARG IROH_RELAY_VERSION
# What the relay's cryptography and the forwarder's libraries need to
# compile.
RUN apt-get update \
    && apt-get install -y --no-install-recommends cmake clang \
    && rm -rf /var/lib/apt/lists/*
RUN cargo install iroh-relay --version "${IROH_RELAY_VERSION}" --locked --features server --root /out
COPY --from=workspace Cargo.toml Cargo.lock rust-toolchain.toml /src/
COPY --from=workspace crates /src/crates
RUN cargo build --release --locked --manifest-path /src/Cargo.toml -p cortex-call-forwarder \
    && cp /src/target/release/cortex-call-forwarder /out/bin/cortex-call-forwarder

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --gid 10001 relay \
    && useradd --uid 10001 --gid 10001 --home-dir /var/lib/relay --create-home relay \
    && mkdir -p /var/lib/relay/certs /etc/relay \
    && chown -R relay:relay /var/lib/relay /etc/relay
COPY --from=builder /out/bin/iroh-relay /usr/local/bin/iroh-relay
COPY --from=builder /out/bin/cortex-call-forwarder /usr/local/bin/cortex-call-forwarder
COPY entrypoint.sh /usr/local/bin/relay-entrypoint
# Ports 80 and 443 are bound by a user that is not root.
RUN chmod 0755 /usr/local/bin/relay-entrypoint \
    && apt-get update && apt-get install -y --no-install-recommends libcap2-bin \
    && setcap cap_net_bind_service=+ep /usr/local/bin/iroh-relay \
    && apt-get purge -y libcap2-bin && apt-get autoremove -y && rm -rf /var/lib/apt/lists/*

USER relay
WORKDIR /var/lib/relay
VOLUME ["/var/lib/relay/certs"]

# 80: HTTP (the certificate's challenge, the captive-portal check, and the
#     relay itself when TLS is ended in front of it).
# 443: the relay, over HTTPS.
# 7842/udp: QUIC address discovery, which lets two computers find a direct
#     path to each other more often.
# 7843/udp: the call forwarder, when it runs.
# 9090: metrics, for the cluster only.
EXPOSE 80 443 7842/udp 7843/udp 9090

HEALTHCHECK --interval=30s --timeout=5s --start-period=20s --retries=3 \
    CMD /usr/local/bin/relay-entrypoint healthcheck

ENTRYPOINT ["/usr/local/bin/relay-entrypoint"]
