#!/usr/bin/env bash
# Write the signed list of downloads the Rune desktop app updates from.
#
# Usage:
#   scripts/rune-feed.sh --version 1.2.3 --sequence 42 \
#     --url-base https://example.test/releases/download/v1.2.3 \
#     --out archductor-desktop-update.json \
#     (--key-env NAME | --key-file <seed>) <file>...
#
# Each <file> is something scripts/rune-package.sh made. Its name says which
# system it is for; a file whose name says nothing is an error, not skipped.
# The feed says each file is at <url-base>/<its name>.
#
# --sequence must be higher than every feed published before on the same
# channel: an app refuses a feed numbered below one it has already accepted,
# which is what stops an old, vulnerable release being served again.
#
# The key is the base64 Ed25519 seed. With --key-env it is read from that
# environment variable by the signing tool; this script never reads it,
# prints it or passes it as an argument.
#
# Environment:
#   RUNE_TOOLS   folder from scripts/rune-tools.sh. Required.
set -euo pipefail

# The same three names as `src/os/updater/identity.rs` in crates/rune-desktop.
app="archductor-desktop"
artifact="desktop"
channel="stable"

version="" sequence="" url_base="" out="" key=() key_file=""
files=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) version="$2"; shift 2 ;;
    --sequence) sequence="$2"; shift 2 ;;
    --url-base) url_base="${2%/}"; shift 2 ;;
    --out) out="$2"; shift 2 ;;
    --key-env) key=(--key-env "$2"); shift 2 ;;
    --key-file) key_file="$2"; shift 2 ;;
    --*) echo "unknown argument: $1" >&2; exit 2 ;;
    *) files+=("$1"); shift ;;
  esac
done
: "${version:?--version is required}" "${sequence:?--sequence is required}"
: "${url_base:?--url-base is required}" "${out:?--out is required}"
: "${RUNE_TOOLS:?set RUNE_TOOLS to the folder from scripts/rune-tools.sh}"
[[ ${#files[@]} -gt 0 ]] || { echo "no files to list" >&2; exit 2; }

# A Windows shell rewrites arguments that look like paths, and `file@url`
# looks like a list of them: the address came out as `http;\\host;port`.
# So the rewriting is turned off for the signing tool, and each path is
# given to it the way Windows writes one.
exe=""
native() { echo "$1"; }
case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*)
    exe=".exe"
    native() { cygpath -w "$1"; }
    export MSYS2_ARG_CONV_EXCL='*' MSYS_NO_PATHCONV=1
    ;;
esac
if [[ -n "$key_file" ]]; then key=(--key-file "$(native "$key_file")"); fi
[[ ${#key[@]} -gt 0 ]] || { echo "one of --key-env or --key-file is required" >&2; exit 2; }

# The name each system's updater asks the feed for. The macOS dmg is under
# the name the app looks up, which is not the one `rune bundle` records.
target_of() {
  case "$1" in
    *-macos-aarch64.app.zip) echo darwin-aarch64 ;;
    *-macos-x86_64.app.zip) echo darwin-x86_64 ;;
    *-macos-aarch64.dmg) echo macos-arm64-dmg ;;
    *-macos-x86_64.dmg) echo macos-x64-dmg ;;
    *-linux-x86_64.AppImage) echo linux-x86_64-appimage ;;
    *-linux-aarch64.AppImage) echo linux-aarch64-appimage ;;
    *_amd64.deb) echo linux-x86_64-deb ;;
    *_arm64.deb) echo linux-aarch64-deb ;;
    *-windows-x86_64.zip) echo windows-x86_64 ;;
    *-windows-x86_64-setup.exe) echo windows-x64-setup ;;
    *) return 1 ;;
  esac
}

targets=()
for file in "${files[@]}"; do
  name="$(basename "$file")"
  target="$(target_of "$name")" || { echo "no system is known for $name" >&2; exit 1; }
  targets+=(--target "$target=$(native "$file")@$url_base/$name")
done

"$RUNE_TOOLS/bin/rune-update-sign$exe" manifest \
  --app "$app" --artifact "$artifact" --channel "$channel" \
  --version "$version" --sequence "$sequence" \
  "${targets[@]}" "${key[@]}" --out "$(native "$out")"
echo "wrote $out: $version, sequence $sequence, ${#files[@]} downloads"
