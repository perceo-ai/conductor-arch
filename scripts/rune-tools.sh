#!/usr/bin/env bash
# Install the two Rune tools packaging needs, at the Rune revision the app is
# pinned to: `rune` (its `bundle` command builds the installers) and
# `rune-update-sign` (signs the update feed).
#
# Usage:
#   scripts/rune-tools.sh <folder>
#
# Leaves <folder>/bin/rune and <folder>/bin/rune-update-sign. Does nothing for
# a tool that is already there, so a cached folder costs nothing.
set -euo pipefail

root="${1:?usage: rune-tools.sh <folder>}"
repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crate="$repo/crates/rune-desktop"
rev="$(sed -n 's/^rune = .*rev = "\([0-9a-f]*\)".*/\1/p' "$crate/Cargo.toml")"
[[ -n "$rev" ]] || { echo "could not read the Rune revision from $crate/Cargo.toml" >&2; exit 1; }

exe=""
case "$(uname -s)" in MINGW* | MSYS* | CYGWIN*) exe=".exe" ;; esac

install() { # binary, crate, extra cargo arguments...
  local binary="$1" package="$2"
  shift 2
  if [[ -x "$root/bin/$binary$exe" ]]; then
    return
  fi
  echo "installing $binary at Rune $rev"
  # From the app's folder, for its pinned toolchain.
  (cd "$crate" && cargo install --quiet --locked --git https://github.com/anomalyco/rune \
    --rev "$rev" "$package" --bin "$binary" --root "$root" "$@")
}

install rune rune-cli
install rune-update-sign rune-update --features manifest-sign
