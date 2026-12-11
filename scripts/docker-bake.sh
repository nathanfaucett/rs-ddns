#!/bin/sh
set -eu

cd "$(dirname "$0")/.."

VERSION=$(awk -F '"' '/^version = "/ { print $2; exit }' Cargo.toml)
if [ -z "$VERSION" ]; then
  echo "Could not read package version from Cargo.toml" >&2
  exit 1
fi
export VERSION

exec docker buildx bake "$@"
