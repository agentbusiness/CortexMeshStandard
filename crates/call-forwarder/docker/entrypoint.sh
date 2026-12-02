#!/bin/sh
# Writes the relay's configuration from the environment and runs it, with the
# call forwarder beside it when FORWARDER_SECRET is set (the SDK's
# `docs/relay.md`).
#
#   RELAY_TLS        letsencrypt | manual | off      (default: letsencrypt)
#   RELAY_HOSTNAME   the relay's public name          (needed unless RELAY_TLS=off)
#   RELAY_CONTACT    an email for the certificate     (letsencrypt)
#   RELAY_CERT       certificate file, PEM            (manual; default /run/secrets/relay_cert)
#   RELAY_KEY        private key file, PEM            (manual; default /run/secrets/relay_key)
#   RELAY_HTTP_PORT  default 80
#   RELAY_HTTPS_PORT default 443
#   RELAY_QUIC_PORT  default 7842
#   RELAY_METRICS_PORT default 9090
#   RELAY_ALLOW      the ids of the only computers that may use the relay,
#                    with commas between them; empty: any computer may
#   RELAY_CONFIG     a configuration file of your own, used as it is
#
#   FORWARDER_SECRET the call forwarder's key, 64 hex digits; empty: no forwarder
#   FORWARDER_SOFTWARE the software ids of the apps whose calls it carries
#                    (`cortex_mesh::Config::software`), with commas between
#                    them; needed with FORWARDER_SECRET
#   FORWARDER_PORT   its UDP port, default 7843
#   FORWARDER_RELAY  the relay computers find it through; default: this relay,
#                    https://RELAY_HOSTNAME
#   FORWARDER_ALLOW  the ids of the only computers it serves; default: RELAY_ALLOW
set -eu

# Runs the relay with the configuration file "$1" (the rest goes to the relay
# as it is), and the call forwarder beside it when it has a key. When either
# ends, the other is stopped and the container ends with it, so whatever
# restarts the container brings both back.
run() {
  config_file="$1"
  shift
  if [ -z "${FORWARDER_SECRET:-}" ]; then
    exec iroh-relay --config-path "${config_file}" "$@"
  fi
  if [ -z "${FORWARDER_RELAY:-}" ] && [ -n "${RELAY_HOSTNAME:-}" ]; then
    FORWARDER_RELAY="https://${RELAY_HOSTNAME}"
  fi
  export FORWARDER_RELAY="${FORWARDER_RELAY:-}"
  export FORWARDER_SOFTWARE="${FORWARDER_SOFTWARE:-}"
  export FORWARDER_ALLOW="${FORWARDER_ALLOW:-${RELAY_ALLOW:-}}"
  iroh-relay --config-path "${config_file}" "$@" &
  relay=$!
  cortex-call-forwarder &
  forwarder=$!
  trap 'kill "${relay}" "${forwarder}" 2>/dev/null; wait; exit 0' TERM INT
  while kill -0 "${relay}" 2>/dev/null && kill -0 "${forwarder}" 2>/dev/null; do
    sleep 1
  done
  kill "${relay}" "${forwarder}" 2>/dev/null || true
  wait
  exit 1
}

http_port="${RELAY_HTTP_PORT:-80}"
https_port="${RELAY_HTTPS_PORT:-443}"
quic_port="${RELAY_QUIC_PORT:-7842}"
metrics_port="${RELAY_METRICS_PORT:-9090}"
tls="${RELAY_TLS:-letsencrypt}"

if [ "${1:-}" = "healthcheck" ]; then
  if [ "${tls}" = "off" ]; then
    exec curl -fsS -o /dev/null "http://127.0.0.1:${http_port}/healthz"
  fi
  # The certificate is for the public name, not for this address.
  exec curl -fsSk -o /dev/null "https://127.0.0.1:${https_port}/healthz"
fi

if [ -n "${RELAY_CONFIG:-}" ]; then
  run "${RELAY_CONFIG}" "$@"
fi

config=/etc/relay/config.toml

{
  echo "enable_relay = true"
  echo "http_bind_addr = \"[::]:${http_port}\""
  echo "enable_metrics = true"
  echo "metrics_bind_addr = \"[::]:${metrics_port}\""
  # Only the computers named may relay through here; the rest are refused.
  if [ -n "${RELAY_ALLOW:-}" ]; then
    list=""
    old_ifs="${IFS}"
    IFS=","
    for id in ${RELAY_ALLOW}; do
      id="$(printf '%s' "${id}" | tr -d '[:space:]')"
      [ -n "${id}" ] || continue
      case "${id}" in
        *[!0-9A-Za-z]*) echo "RELAY_ALLOW holds something that is not a computer's id: ${id}" >&2; exit 1 ;;
      esac
      list="${list}${list:+, }\"${id}\""
    done
    IFS="${old_ifs}"
    echo "access = { allowlist = [${list}] }"
  fi
} > "${config}"

case "${tls}" in
  off)
    # TLS is ended in front of the relay (an ingress or load balancer that
    # passes WebSocket upgrades through). Address discovery needs a
    # certificate of the relay's own, so it is off here.
    echo "enable_quic_addr_discovery = false" >> "${config}"
    ;;
  letsencrypt)
    : "${RELAY_HOSTNAME:?RELAY_HOSTNAME is the relay's public name}"
    : "${RELAY_CONTACT:?RELAY_CONTACT is an email address for the certificate}"
    {
      echo "enable_quic_addr_discovery = true"
      echo "[tls]"
      echo "https_bind_addr = \"[::]:${https_port}\""
      echo "quic_bind_addr = \"[::]:${quic_port}\""
      echo "hostname = \"${RELAY_HOSTNAME}\""
      echo "cert_mode = \"LetsEncrypt\""
      echo "cert_dir = \"/var/lib/relay/certs\""
      echo "contact = \"${RELAY_CONTACT}\""
    } >> "${config}"
    ;;
  manual)
    : "${RELAY_HOSTNAME:?RELAY_HOSTNAME is the relay's public name}"
    cert="${RELAY_CERT:-/run/secrets/relay_cert}"
    key="${RELAY_KEY:-/run/secrets/relay_key}"
    [ -r "${cert}" ] || { echo "the certificate ${cert} cannot be read" >&2; exit 1; }
    [ -r "${key}" ] || { echo "the private key ${key} cannot be read" >&2; exit 1; }
    {
      echo "enable_quic_addr_discovery = true"
      echo "[tls]"
      echo "https_bind_addr = \"[::]:${https_port}\""
      echo "quic_bind_addr = \"[::]:${quic_port}\""
      echo "hostname = \"${RELAY_HOSTNAME}\""
      echo "cert_mode = \"Manual\""
      echo "cert_dir = \"/var/lib/relay/certs\""
      echo "manual_cert_path = \"${cert}\""
      echo "manual_key_path = \"${key}\""
    } >> "${config}"
    ;;
  *)
    echo "RELAY_TLS is letsencrypt, manual or off" >&2
    exit 1
    ;;
esac

run "${config}" "$@"
