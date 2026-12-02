#!/usr/bin/env bash
# Builds a relay, with the call forwarder in it, as one linux/amd64 image and,
# with --push, uploads it to a registry (the SDK's `docs/relay.md`).
#
#   crates/call-forwarder/build-image.sh <repository>          # build, keep it here
#   crates/call-forwarder/build-image.sh <repository> --push   # build and upload
#
# <repository> is where the image goes (`<user>/<name>` on Docker Hub).
# Uploading needs `docker login` first. The image gets two tags: the relay's
# version and `latest`.
#
# The relay's version is read from the SDK's Cargo.lock, so the relay always
# speaks the protocol version the apps on the SDK do. On a Mac with Apple
# silicon the build runs emulated and takes a while (both are compiled inside).
set -euo pipefail

usage="usage: crates/call-forwarder/build-image.sh <repository> [--push]"
repository=""
mode=""
for word in "$@"; do
  case "${word}" in
    --push) mode="--push" ;;
    -*) echo "${usage}" >&2; exit 2 ;;
    *) repository="${word}" ;;
  esac
done
if [ -z "${repository}" ]; then
  echo "${usage}" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
version="$(awk '/^name = "iroh-relay"$/ { getline; gsub(/version = |"/, ""); print; exit }' "${root}/Cargo.lock")"
if [ -z "${version}" ]; then
  echo "the relay's version could not be read from Cargo.lock" >&2
  exit 1
fi

if ! docker info >/dev/null 2>&1; then
  echo "Docker is not running: start it and run this again" >&2
  exit 1
fi

output="--load"
if [ "${mode}" = "--push" ]; then
  output="--push"
fi

echo "Building ${repository}:${version} (also tagged latest) for linux/amd64"
docker buildx build \
  --platform linux/amd64 \
  --build-arg "IROH_RELAY_VERSION=${version}" \
  --build-context "workspace=${root}" \
  --tag "${repository}:${version}" \
  --tag "${repository}:latest" \
  --file "${root}/crates/call-forwarder/docker/Dockerfile" \
  ${output} \
  "${root}/crates/call-forwarder/docker"

if [ "${mode}" = "--push" ]; then
  echo "Uploaded ${repository}:${version} and ${repository}:latest"
else
  echo "Built ${repository}:${version}. Run this again with --push to upload it."
fi
