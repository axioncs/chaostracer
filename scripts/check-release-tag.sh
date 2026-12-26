#!/bin/sh
# Usage: check-release-tag.sh TAG [CARGO_TOML]
# Fails unless TAG is "v" followed by the [package] version.
set -eu

tag=${1:?usage: check-release-tag.sh TAG [CARGO_TOML]}
manifest=${2:-Cargo.toml}

version=$(awk '
  /^\[/ { in_package = ($0 == "[package]") }
  in_package && /^version[ \t]*=/ { split($0, part, "\""); print part[2]; exit }
' "$manifest")

if [ -z "$version" ]; then
  echo "::error::no [package] version found in $manifest" >&2
  exit 1
fi

if [ "$tag" != "v$version" ]; then
  echo "::error::tag '$tag' does not match Cargo.toml version '$version' (expected 'v$version')" >&2
  exit 1
fi

echo "tag $tag matches Cargo.toml"
