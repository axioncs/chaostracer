#!/bin/sh
set -eu

script=$(dirname "$0")/check-release-tag.sh
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cat > "$tmp/Cargo.toml" <<'TOML'
[workspace.package]
version = "9.9.9"

[package]
name = "x"
version = "1.2.3-beta.1"

[dependencies.y]
version = "4.5.6"
TOML
printf '[package]\nname = "x"\n' > "$tmp/no-version.toml"

expect() {
  want=$1
  shift
  if sh "$script" "$@" >/dev/null 2>&1; then got=pass; else got=fail; fi
  if [ "$got" != "$want" ]; then
    echo "FAIL: $* -> $got, wanted $want" >&2
    exit 1
  fi
}

expect pass v1.2.3-beta.1 "$tmp/Cargo.toml"
expect fail 1.2.3-beta.1 "$tmp/Cargo.toml"
expect fail v1.2.3 "$tmp/Cargo.toml"
expect fail v4.5.6 "$tmp/Cargo.toml"
expect fail v9.9.9 "$tmp/Cargo.toml"
expect fail v1.2.3 "$tmp/no-version.toml"
echo "check-release-tag: ok"
