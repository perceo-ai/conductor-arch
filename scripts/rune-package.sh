#!/usr/bin/env bash
# Package the Rune desktop app for the system this runs on.
#
# Takes an app executable that is already built, puts the background service
# and the command line tool inside it, and makes what people install:
#
#   macOS    Archductor.app, a zip of it (what the updater installs), a dmg
#   Linux    an AppImage (updates itself) and a deb (told about updates)
#   Windows  a zip (what the updater installs) and a setup program
#
# Usage:
#   scripts/rune-package.sh --version 1.2.3 --app <executable> \
#     --sidecars <folder with archcar and archductor> --out <folder> \
#     [--formats app,app-zip,dmg]
#
# Environment:
#   RUNE_TOOLS            folder from scripts/rune-tools.sh. Required.
#   APPLE_SIGN_IDENTITY   macOS: "Developer ID Application: ..." to sign with.
#                         Unset: signed ad hoc, which only runs on this Mac.
#   APPLE_NOTARY_PROFILE  macOS: a notarytool keychain profile. Set: the app
#                         and the dmg are notarized and stapled.
#   APPIMAGETOOL          Linux: path to appimagetool. Default: on PATH.
#   RUNE_APP_NAME, RUNE_APP_ID, RUNE_APP_SLUG
#                         The app's name, identifier and file name. Default:
#                         the released app's.
#
# The names below are the other end of `src/os/updater/identity.rs` and
# `src/daemon/sidecar.rs` in crates/rune-desktop: the updater finds an
# install by them, and the app finds its background service by them.
set -euo pipefail

# Overridable for a build that installs beside the released app under its
# own name (the dev flavor, `src/os/flavor.rs`). The app it packages must
# have been compiled to match.
app_name="${RUNE_APP_NAME:-Archductor}"
app_id="${RUNE_APP_ID:-ai.perceo.archductor}"
slug="${RUNE_APP_SLUG:-archductor-desktop}"

version="" app="" sidecars="" out="" formats=""
while [[ $# -gt 0 ]]; do
  case "$1" in
    --version) version="$2" ;;
    --app) app="$2" ;;
    --sidecars) sidecars="$2" ;;
    --out) out="$2" ;;
    --formats) formats="$2" ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
  shift 2
done
: "${version:?--version is required}" "${app:?--app is required}"
: "${sidecars:?--sidecars is required}" "${out:?--out is required}"
: "${RUNE_TOOLS:?set RUNE_TOOLS to the folder from scripts/rune-tools.sh}"

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
assets="$repo/crates/rune-desktop/packaging"

case "$(uname -s)" in
  Darwin) os=macos exe="" icon="$assets/icon.icns" inside="bin/" ;;
  Linux) os=linux exe="" icon="$assets/icon.png" inside="bin/" ;;
  # Beside the app's executable, where Archductor already looks.
  MINGW* | MSYS* | CYGWIN*) os=windows exe=".exe" icon="$assets/icon.ico" inside="" ;;
  *) echo "unsupported system: $(uname -s)" >&2; exit 2 ;;
esac
if [[ -z "$formats" ]]; then
  case "$os" in
    macos) formats="app,app-zip,dmg" ;;
    linux) formats="appimage,deb" ;;
    windows) formats="win-zip,win-setup" ;;
  esac
fi

# `rune bundle` names every file after the executable it is given, and reads
# the Cargo package around the folder it runs in. A scratch folder outside
# the repository gives it the installed name and nothing else to read.
stage="$(mktemp -d)"
trap 'rm -rf "${stage:?}"' EXIT
cp "$app" "$stage/$slug$exe"
cp "$sidecars/archcar$exe" "$sidecars/archductor$exe" "$stage/"
chmod +x "$stage/$slug$exe" "$stage/archcar$exe" "$stage/archductor$exe"

# Paths are relative to the scratch folder, where the tool runs: a Windows
# shell rewrites an absolute path inside `from:to` into something else.
arguments=(
  bundle
  --bin-path "$slug$exe"
  --name "$app_name"
  --id "$app_id"
  --version "$version"
  --icon "$icon"
  --copyright "Copyright © Perceo"
  --resource "archcar$exe:${inside}archcar$exe"
  --resource "archductor$exe:${inside}archductor$exe"
  --format "$formats"
  --out-dir "$out"
)

if [[ "$os" == linux ]]; then
  arguments+=(--category "Development;IDE;")
fi
if [[ "$os" == macos ]]; then
  arguments+=(--category "public.app-category.developer-tools")
  # Every program that signs, packs or talks to Apple goes through
  # rune-macos-step.sh, which says what runs and gives up on a hang.
  export RUNE_STEP_PATH="$PATH"
  steps="$stage/steps"
  mkdir "$steps"
  for tool in codesign ditto xcrun hdiutil; do
    ln -s "$repo/scripts/rune-macos-step.sh" "$steps/$tool"
  done
  exec 3>&1
  if [[ -n "${APPLE_SIGN_IDENTITY:-}" ]]; then
    # `rune bundle` signs the app as a whole. Programs under Resources are
    # sealed into that signature as files, not signed as programs, and
    # Apple's notary refuses a program that is not signed itself.
    for sidecar in archcar archductor; do
      "$steps/codesign" --force --options runtime --timestamp \
        --sign "$APPLE_SIGN_IDENTITY" "$stage/$sidecar"
    done
    arguments+=(--sign-identity "$APPLE_SIGN_IDENTITY")
    if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
      arguments+=(--notarize)
    fi
  else
    arguments+=(--sign-identity -)
  fi
fi

mkdir -p "$out"
(cd "$stage" && PATH="${steps:+$steps:}$PATH" "$RUNE_TOOLS/bin/rune$exe" "${arguments[@]}")

if [[ "$os" == macos ]]; then
  codesign --verify --strict --deep "$out/$app_name.app"
fi
echo "packaged $app_name $version in $out:"
ls -l "$out"
