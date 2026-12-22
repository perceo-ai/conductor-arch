#!/usr/bin/env bash
# WP-29 spike: prove that rune-update installs an update and relaunches.
#
# Builds crates/rune-desktop/examples/update_spike.rs at two versions, bundles
# and signs both as .app bundles, publishes the newer one on a loopback feed
# signed with a fresh Ed25519 key, launches the older one and waits for the
# newer one to come up in its place. Then it checks that tampered updates are
# refused. macOS only; the app opens a small window for a few seconds per case.
#
# Usage:
#   scripts/rune-update-spike.sh
#
# Environment:
#   SPIKE_SIGN_IDENTITY  codesign identity. Default "-" (ad hoc). Give a
#                        "Developer ID Application: ..." identity to also
#                        enforce the Apple team on the update.
#   SPIKE_TEAM_ID        Apple Team ID the update must be signed by. Default:
#                        read from the identity; empty for ad hoc.
#   SPIKE_WORK           scratch folder. Default: a new folder under
#                        $CARGO_TARGET_DIR/update-spike.
#   SPIKE_PORT           loopback port for the feed. Default 47811.
#   SPIKE_CASES          space-separated cases to run. Default: all.
#
# The feed is plain HTTP on 127.0.0.1, which rune-update accepts only in debug
# builds. Release builds require HTTPS.
set -euo pipefail

[[ "$(uname -s)" == "Darwin" ]] || { echo "this spike runs on macOS only" >&2; exit 2; }

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crate="$repo/crates/rune-desktop"
target="${CARGO_TARGET_DIR:-$crate/target}"
rune_rev="$(sed -n 's/^rune = .*rev = "\([0-9a-f]*\)".*/\1/p' "$crate/Cargo.toml")"

identity="${SPIKE_SIGN_IDENTITY:--}"
team="${SPIKE_TEAM_ID-}"
if [[ -z "$team" && "$identity" != "-" ]]; then
  team="$(sed -n 's/.*(\([A-Z0-9]\{10\}\))$/\1/p' <<<"$identity")"
fi
port="${SPIKE_PORT:-47811}"
cases="${SPIKE_CASES:-install wrong-key tampered-payload wrong-team}"
work="${SPIKE_WORK:-$target/update-spike/run-$(date +%Y%m%d-%H%M%S)}"

app_name="Archductor Update Spike"
bundle_id="ai.perceo.archductor.update-spike"
exe_name="update-spike"
old_version="0.0.1"
new_version="0.0.2"
target_key="darwin-$(uname -m | sed 's/arm64/aarch64/')"

mkdir -p "$work"
echo "work folder: $work"

# --- build -------------------------------------------------------------------

tools="$target/update-spike/tools"
sign="$tools/bin/rune-update-sign"
if [[ ! -x "$sign" ]]; then
  echo "building rune-update-sign at Rune $rune_rev"
  (cd "$crate" && cargo install --quiet --git https://github.com/anomalyco/rune \
    --rev "$rune_rev" rune-update --bin rune-update-sign --features manifest-sign \
    --root "$tools")
fi

build() { # version -> binary path
  (cd "$crate" && UPDATE_SPIKE_VERSION="$1" cargo build --quiet --example update_spike)
  cp "$target/debug/examples/update_spike" "$work/$exe_name-$1"
}
echo "building the spike app at $old_version and $new_version"
build "$old_version"
build "$new_version"

# --- bundle and sign ---------------------------------------------------------

make_app() { # version, folder, identity
  local app="$2/$app_name.app"
  rm -rf "$2"
  mkdir -p "$app/Contents/MacOS"
  cp "$work/$exe_name-$1" "$app/Contents/MacOS/$exe_name"
  cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
  <key>CFBundleIdentifier</key><string>$bundle_id</string>
  <key>CFBundleName</key><string>$app_name</string>
  <key>CFBundleExecutable</key><string>$exe_name</string>
  <key>CFBundleShortVersionString</key><string>$1</string>
  <key>CFBundleVersion</key><string>$1</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
  local flags=(--force --sign "$3")
  [[ "$3" == "-" ]] || flags+=(--options runtime --timestamp)
  codesign "${flags[@]}" "$app" 2>/dev/null
  codesign --verify --strict "$app"
}

release="$work/release"
make_app "$new_version" "$release/good" "$identity"
ditto -c -k --keepParent "$release/good/$app_name.app" "$release/good.zip"
make_app "$new_version" "$release/adhoc" "-"
ditto -c -k --keepParent "$release/adhoc/$app_name.app" "$release/adhoc.zip"

# --- sign the feeds ----------------------------------------------------------

keygen() { # seed file -> public key hex
  "$sign" keygen --out "$1" --force | sed -n 's/^public_key_hex: //p'
}
pubkey="$(keygen "$work/release.seed")"
keygen "$work/other.seed" >/dev/null

feed="$work/feed"
mkdir -p "$feed"
manifest() { # case, zip, seed
  mkdir -p "$feed/$1"
  cp "$2" "$feed/$1/update.zip"
  "$sign" manifest --app archductor-update-spike --artifact desktop --channel stable \
    --version "$new_version" --sequence 2 \
    --target "$target_key=$feed/$1/update.zip@http://127.0.0.1:$port/$1/update.zip" \
    --key-file "$3" --out "$feed/$1/latest.json"
}
manifest install "$release/good.zip" "$work/release.seed"
manifest wrong-key "$release/good.zip" "$work/other.seed"
manifest tampered-payload "$release/good.zip" "$work/release.seed"
# Same length, different bytes: the manifest's size and signature still match.
printf 'X' | dd of="$feed/tampered-payload/update.zip" bs=1 seek=4096 conv=notrunc 2>/dev/null
manifest wrong-team "$release/adhoc.zip" "$work/release.seed"

python3 -m http.server "$port" --bind 127.0.0.1 --directory "$feed" >"$work/feed.log" 2>&1 &
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
for _ in $(seq 50); do
  curl -fsS -o /dev/null "http://127.0.0.1:$port/install/latest.json" 2>/dev/null && break
  sleep 0.1
done

# --- run the cases -----------------------------------------------------------

installed_version() {
  /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$1/Contents/Info.plist"
}

# Launches the old version against one feed and waits for the run to settle.
run_case() { # case -> the version installed afterwards
  local dir="$work/case-$1"
  make_app "$old_version" "$dir/install" "$identity"
  local app="$dir/install/$app_name.app"
  : >"$dir/install/spike.log"
  UPDATE_SPIKE_FEED="http://127.0.0.1:$port/$1/latest.json" \
    UPDATE_SPIKE_PUBKEY="$pubkey" \
    UPDATE_SPIKE_TEAM="$team" \
    UPDATE_SPIKE_UPDATES_DIR="$dir/updates" \
    "$app/Contents/MacOS/$exe_name" >/dev/null 2>"$dir/stderr.log" &
  # Settled when a process says it is done and no spike process is left.
  for _ in $(seq 150); do
    sleep 1
    if grep -q 'done: ' "$dir/install/spike.log" && ! pgrep -f "$dir/install" >/dev/null; then
      break
    fi
  done
  pkill -f "$dir/install" 2>/dev/null || true
  installed_version "$app"
}

failures=0
expect() { # case, wanted version, wanted log pattern
  local dir="$work/case-$1" got
  echo
  echo "== case: $1"
  got="$(run_case "$1")"
  sed 's/^/   /' "$dir/install/spike.log"
  if [[ -f "$dir/updates/apply.log" ]]; then
    echo "   -- update helper log"
    sed 's/^/   /' "$dir/updates/apply.log"
  fi
  if [[ "$got" == "$2" ]] && grep -Eq "$3" "$dir/install/spike.log" \
    && codesign --verify --strict "$dir/install/$app_name.app"; then
    echo "PASS $1: installed version is $got"
  else
    echo "FAIL $1: installed version is $got, wanted $2 and a log line matching /$3/"
    failures=$((failures + 1))
  fi
}

for case in $cases; do
  case "$case" in
    install) expect install "$new_version" "^\[v$new_version pid [0-9]+\] first frame drawn" ;;
    wrong-key) expect wrong-key "$old_version" "^\[v$old_version .*done: updater error" ;;
    tampered-payload) expect tampered-payload "$old_version" "^\[v$old_version .*done: updater error" ;;
    wrong-team)
      if [[ -z "$team" ]]; then
        echo; echo "SKIP wrong-team: needs a Developer ID identity (SPIKE_SIGN_IDENTITY)"
      else
        expect wrong-team "$old_version" "^\[v$old_version .*done: updater error"
      fi ;;
    *) echo "unknown case: $case" >&2; exit 2 ;;
  esac
done

echo
if ((failures)); then
  echo "$failures case(s) failed. Evidence kept in $work"
  exit 1
fi
echo "all cases passed. Evidence kept in $work"
