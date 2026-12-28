#!/usr/bin/env bash
# Prove that the Rune desktop app updates itself, on the system this runs on.
#
# Builds the real app at two versions, packages both the way a release is
# packaged (scripts/rune-package.sh), installs the older one in a scratch
# folder and serves the newer one from a feed on this machine, signed with a
# key made up for the run. Then:
#
#   wrong-key         a feed signed with another key is refused
#   tampered-payload  a download that does not match its feed is refused
#   wrong-team        macOS: an app signed by someone else is refused
#   install           the older version installs the newer one and starts it,
#                     and the background service it started is still running
#   older             a feed numbered below the one just accepted is refused
#
# It never touches the published feed or the release key: the feed address
# and the key are compiled into the two builds it makes, and those builds are
# thrown away with the scratch folder.
#
# Usage:
#   scripts/rune-update-proof.sh
#
# Environment:
#   PROOF_WORK            scratch folder. Default: a new temporary folder.
#   PROOF_PORT            port for the feed on 127.0.0.1. Default 47811.
#   PROOF_CASES           space-separated cases. Default: all for this system.
#   APPLE_SIGN_IDENTITY   macOS, required: the Developer ID identity. The app
#                         only accepts updates signed by Archductor's team.
#   APPLE_NOTARY_PROFILE  macOS, optional: notarize the newer version, as a
#                         release is.
#   APPIMAGETOOL          Linux: path to appimagetool. Default: on PATH.
#
# The app opens a window for each case, so this needs a display: run it under
# `xvfb-run` on a Linux machine without one. The feed is plain HTTP on
# 127.0.0.1, which the updater accepts only in a debug build; a release build
# takes HTTPS only.
set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
crate="$repo/crates/rune-desktop"
port="${PROOF_PORT:-47811}"
work="${PROOF_WORK:-$(mktemp -d)}"
mkdir -p "$work"
work="$(cd "$work" && pwd -P)"
: "${work:?}"
old="0.0.1" new="0.0.2" newer="0.0.3"
slug="archductor-desktop"

case "$(uname -s)" in
  Darwin) os=macos exe="" payload="$slug-macos-$(uname -m | sed 's/arm64/aarch64/').app.zip" ;;
  Linux) os=linux exe="" payload="$slug-linux-$(uname -m).AppImage" ;;
  MINGW* | MSYS* | CYGWIN*) os=windows exe=".exe" payload="$slug-windows-x86_64.zip" ;;
  *) echo "unsupported system: $(uname -s)" >&2; exit 2 ;;
esac
team_case=""
if [[ "$os" == macos ]]; then team_case="wrong-team"; fi
cases="${PROOF_CASES:-wrong-key tampered-payload $team_case install older}"
if [[ "$os" == macos && -z "${APPLE_SIGN_IDENTITY:-}" ]]; then
  echo "macOS needs APPLE_SIGN_IDENTITY: the app refuses updates from any other team" >&2
  exit 2
fi
echo "work folder: $work"

# --- tools, a key for this run, and the builds --------------------------------

export RUNE_TOOLS="${RUNE_TOOLS:-$work/tools}"
"$repo/scripts/rune-tools.sh" "$RUNE_TOOLS"
sign="$RUNE_TOOLS/bin/rune-update-sign$exe"

keygen() { # seed file -> public key, hex
  "$sign" keygen --out "$1" --force | sed -n 's/^public_key_hex: //p' | tr -d '\r'
}
public_key="$(keygen "$work/run.seed")"
keygen "$work/other.seed" >/dev/null
[[ ${#public_key} -eq 64 ]] || { echo "could not make a key for the run" >&2; exit 1; }

feed_url="http://127.0.0.1:$port/feed.json"
target="${CARGO_TARGET_DIR:-$crate/target}"
build() { # version
  echo "building the app at $1"
  (cd "$crate" && ARCHDUCTOR_RELEASE_VERSION="$1" ARCHDUCTOR_UPDATE_TEST_FEED="$feed_url" \
    ARCHDUCTOR_UPDATE_TEST_KEY="$public_key" cargo build --locked --bin archductor-rune)
  cp "$target/debug/archductor-rune$exe" "$work/app-$1$exe"
}
build "$old"
build "$new"

echo "building the background service and the command line tool"
(cd "$repo" && cargo build --locked --bin archcar --bin archductor)
sidecars="${PROOF_SIDECARS:-$repo/target/debug}"

# --- package both versions ----------------------------------------------------

package() { # version, folder, formats, notarize?
  local notary="${APPLE_NOTARY_PROFILE:-}"
  [[ "$4" == notarize ]] || notary=""
  APPLE_NOTARY_PROFILE="$notary" "$repo/scripts/rune-package.sh" --version "$1" \
    --app "$work/app-$1$exe" --sidecars "$sidecars" --out "$2" --formats "$3"
}
case "$os" in
  macos) old_formats="app" new_formats="app,app-zip" ;;
  linux) old_formats="appimage" new_formats="appimage" ;;
  windows) old_formats="win-setup" new_formats="win-zip" ;;
esac
package "$old" "$work/package-$old" "$old_formats" plain
package "$new" "$work/package-$new" "$new_formats" notarize
if [[ "$os" == macos ]]; then
  # The same app from a signer who is not Archductor.
  APPLE_SIGN_IDENTITY="" package "$new" "$work/package-adhoc" "app,app-zip" plain
fi

# --- the feeds ----------------------------------------------------------------

feed() { # case, payload file, seed, version, sequence
  mkdir -p "$work/feeds/$1"
  cp "$2" "$work/feeds/$1/$payload"
  "$repo/scripts/rune-feed.sh" --version "$4" --sequence "$5" \
    --url-base "http://127.0.0.1:$port" --key-file "$3" \
    --out "$work/feeds/$1/feed.json" "$work/feeds/$1/$payload"
}
good="$work/package-$new/$payload"
feed wrong-key "$good" "$work/other.seed" "$new" 2
feed tampered-payload "$good" "$work/run.seed" "$new" 2
# Same length, different bytes: the feed's size and signature still match.
printf 'X' | dd of="$work/feeds/tampered-payload/$payload" bs=1 seek=4096 conv=notrunc 2>/dev/null
if [[ "$os" == macos ]]; then
  feed wrong-team "$work/package-adhoc/$payload" "$work/run.seed" "$new" 2
fi
feed install "$good" "$work/run.seed" "$new" 2
# A different file from the one installed, or the updater would see what it
# already has and call itself up to date before it looked at the number.
cp "$good" "$work/newer-$payload"
printf 'X' >>"$work/newer-$payload"
feed older "$work/newer-$payload" "$work/run.seed" "$newer" 1

serve="$work/serve"
mkdir -p "$serve"
python="$(command -v python3 || command -v python)"
"$python" -m http.server "$port" --bind 127.0.0.1 --directory "$serve" >"$work/feed-server.log" 2>&1 &
server=$!

# --- running the app ----------------------------------------------------------

# What this script started, and nothing else: on a person's own machine a
# real Archductor and its background service may be running, and they are
# not this script's to stop. So nothing is looked up by name. The app and the
# service write their own process number to their log when they start, and
# each case has its own logs in the scratch folder; those numbers, and the one
# `launch` got from the shell, are all this script ever stops. A number can be
# given to another process later, so each is checked again just before.
recorded() { # app or service -> the numbers written down, one per line
  local dir logs
  for dir in "$work"/case-*/; do
    dir="${dir%/}"
    logs="$(dirname "$(app_log "$dir")")"
    if [[ "$1" == app && -f "$logs/rune-desktop.log" ]]; then
      sed -n 's/.*\[app\] started [^ ]* (process \([0-9][0-9]*\)).*/\1/p' "$logs/rune-desktop.log"
    elif [[ "$1" == service && -f "$logs/archcar.log" ]]; then
      sed -n 's/.*archcar logger initialized pid=\([0-9][0-9]*\).*/\1/p' "$logs/archcar.log"
    elif [[ "$1" == launched && -f "$dir/launched" ]]; then
      cat "$dir/launched"
    fi
  done
}

ours() { # process number -> whether a process of this run has it now
  [[ "$1" =~ ^[1-9][0-9]*$ ]] || return 1
  local what=""
  case "$os" in
    linux)
      # The program runs from where the AppImage is mounted, which says
      # nothing; the home folder it was given is this run's alone.
      what="$({ tr '\0' '\n' <"/proc/$1/environ"; } 2>/dev/null || true)"
      [[ $'\n'"$what" == *$'\n'"HOME=$work/case-"* ]]
      ;;
    macos)
      what="$(ps -ww -o command= -p "$1" || true)"
      [[ "$what" == "$work/case-"* ]]
      ;;
    windows)
      # Without an input of its own it would read the caller's: the list of
      # numbers `live` is going through.
      what="$(powershell.exe -NoProfile -NonInteractive -Command \
        "(Get-CimInstance Win32_Process -Filter 'ProcessId=$1').ExecutablePath" </dev/null | tr -d '\r' || true)"
      what="$(tr '[:upper:]' '[:lower:]' <<<"$what")"
      [[ "$what" == "$(cygpath -w "$work" | tr '[:upper:]' '[:lower:]')\\case-"* ]]
      ;;
  esac
}

live() { # app, service or launched, any of them -> the numbers still running
  local kind number
  for kind in "$@"; do recorded "$kind"; done | sort -un | while read -r number; do
    if ours "$number"; then echo "$number"; fi
  done
}

stop_everything() {
  # Ask, wait until they have gone, then insist: the next case must not
  # find the last one's background service still on its way out.
  local signal number
  for signal in TERM KILL; do
    for number in $(live launched app service); do
      if [[ "$os" == windows ]]; then
        taskkill //F //PID "$number" >/dev/null 2>&1 || true
      else
        kill "-$signal" "$number" 2>/dev/null || true
      fi
    done
    for _ in $(seq 10); do
      [[ -n "$(live launched app service)" ]] || return 0
      sleep 1
    done
  done
}

stop_feed_server() {
  # Only while it is still this shell's own job.
  if [[ $'\n'"$(jobs -pr)"$'\n' == *$'\n'"$server"$'\n'* ]]; then
    kill "$server" 2>/dev/null || true
  fi
}
trap 'stop_everything; stop_feed_server' EXIT

install_old() { # case folder -> sets $program
  local root="$1/install"
  mkdir -p "$root"
  case "$os" in
    macos)
      cp -R "$work/package-$old/Archductor.app" "$root/"
      program="$root/Archductor.app/Contents/MacOS/$slug"
      ;;
    linux)
      cp "$work/package-$old/$slug-linux-$(uname -m).AppImage" "$root/$slug.AppImage"
      chmod +x "$root/$slug.AppImage"
      program="$root/$slug.AppImage"
      ;;
    windows)
      # The real installer, without its window and without starting the app.
      "$work/package-$old/$slug-windows-x86_64-setup.exe" --quiet --no-launch \
        --root "$(cygpath -w "$root/app")"
      program="$root/app/$slug.exe"
      ;;
  esac
  [[ -x "$program" ]] || { echo "the older version did not install at $program" >&2; exit 1; }
}

installed_version() {
  if [[ "$os" == macos ]]; then
    /usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' \
      "${program%/Contents/MacOS/*}/Contents/Info.plist"
  else
    "$program" --version | tr -d '\r' | sed -n "s/^$slug \([^ ]*\) .*/\1/p"
  fi
}

# The app's own folders, per case, so one case's accepted feed and settings
# are not the next one's.
launch() { # case folder
  local home="$1/home"
  mkdir -p "$home"
  (
    for name in $(compgen -e | grep '^ARCHDUCTOR_' || true); do unset "$name"; done
    export ARCHDUCTOR_UPDATE_TEST_ACCEPT=1
    if [[ "$os" == windows ]]; then
      mkdir -p "$home/local" "$home/roaming"
      LOCALAPPDATA="$(cygpath -w "$home/local")"
      APPDATA="$(cygpath -w "$home/roaming")"
      export LOCALAPPDATA APPDATA
    else
      export HOME="$home" XDG_CONFIG_HOME="$home/config" XDG_DATA_HOME="$home/data" \
        XDG_STATE_HOME="$home/state" XDG_CACHE_HOME="$home/cache"
      # No GPU on a build machine.
      [[ "$os" == linux ]] && export RUNE_CPU_FIRST="${RUNE_CPU_FIRST:-only}"
    fi
    "$program" >>"$1/app.out" 2>&1 &
    if [[ "$os" == windows ]]; then
      # The number Windows knows it by, not this shell's.
      cat "/proc/$!/winpid" >>"$1/launched" 2>/dev/null || true
    else
      echo "$!" >>"$1/launched"
    fi
  )
}

app_log() { # case folder -> path of the app's log
  if [[ "$os" == windows ]]; then
    echo "$1/home/local/Archductor/state/logs/rune-desktop.log"
  else
    echo "$1/home/state/archductor/logs/rune-desktop.log"
  fi
}

wait_for_log() { # case folder, text, seconds
  local log
  log="$(app_log "$1")"
  for _ in $(seq "$3"); do
    if [[ -f "$log" ]] && grep -Fq "$2" "$log"; then
      return 0
    fi
    sleep 1
  done
  return 1
}

daemon_pid() {
  local numbers
  numbers="$(live service)"
  echo "${numbers%%$'\n'*}"
}

failures=0
report() { # case, verdict, detail
  printf '%-18s %-6s %s\n' "$1" "$2" "$3" | tee -a "$work/results.txt"
  [[ "$2" == ok ]] || failures=$((failures + 1))
}

running() { # what is running that this script started, for a failure report
  local number
  for number in $(live launched app service); do
    if [[ "$os" == windows ]]; then
      tasklist //FI "PID eq $number" //FO CSV //NH || true
    else
      ps -ww -o pid=,command= -p "$number" || true
    fi
  done
}

# How many copies of the app are running: one, after an update, not the old
# and the new side by side.
app_count() {
  live app | wc -l | tr -d ' '
}

show_log() {
  echo "--- running now ---"
  running
  echo "--- the app's log for $1 ---"
  cat "$(app_log "$work/case-$1")" 2>/dev/null || echo "(no log)"
  echo "--- what the app printed ---"
  cat "$work/case-$1/app.out" 2>/dev/null || true
}

set_feed() {
  rm -rf "${serve:?}"/*
  cp "$work/feeds/$1"/* "$serve/"
}

# A case where the update must be refused: the app says why, and what is
# installed does not change.
refusal_case() { # case, the reason the app must log
  local dir="$work/case-$1"
  set_feed "$1"
  install_old "$dir"
  launch "$dir"
  if wait_for_log "$dir" "update refused ($2)" 180; then
    sleep 3
    local now
    stop_everything
    now="$(installed_version)"
    if [[ "$now" == "$old" ]]; then
      report "$1" ok "refused as $2; still $old"
    else
      report "$1" FAILED "refused, but $now is installed"
    fi
  else
    stop_everything
    report "$1" FAILED "the app never refused the update as $2"
    show_log "$1"
  fi
}

install_case() {
  local dir="$work/case-install"
  set_feed install
  install_old "$dir"
  launch "$dir"
  if ! wait_for_log "$dir" "started $old" 120; then
    report install FAILED "the older version did not start"
    show_log install
    return
  fi
  # The app starts its background service; an update must leave it alone.
  # Read which process that is once the service has settled, not while it
  # is still starting.
  wait_for_log "$dir" "updates: Checking" 60 || true
  local before="" after=""
  for _ in $(seq 60); do
    before="$(daemon_pid || true)"
    [[ -n "$before" ]] && break
    sleep 1
  done
  if wait_for_log "$dir" "started $new" 300; then
    after="$(daemon_pid || true)"
    local now
    now="$(installed_version)"
    # Let the helper finish: it starts the new version before the old one
    # has gone.
    sleep 15
    local copies
    copies="$(app_count)"
    if [[ "$now" != "$new" ]]; then
      report install FAILED "$new started, but $now is installed"
    elif [[ "$copies" != 1 ]]; then
      report install FAILED "$copies copies of the app are running after the update"
      show_log install
    elif [[ -z "$before" || "$before" != "$after" ]]; then
      report install FAILED "the background service did not survive (was '$before', now '$after')"
    else
      report install ok "$old installed $new and started it; the service kept running"
    fi
  else
    report install FAILED "$new never started"
    show_log install
  fi
}

# After `install`: the store has accepted sequence 2. Start the new version
# against a feed numbered 1 that offers something newer still.
older_case() {
  local dir="$work/case-install"
  if ! grep -Fq "started $new" "$(app_log "$dir")" 2>/dev/null; then
    report older FAILED "needs the install case to have passed first"
    return
  fi
  stop_everything
  sleep 5
  set_feed older
  local starts
  starts="$(grep -Fc "started $new" "$(app_log "$dir")")"
  launch "$dir"
  for _ in $(seq 60); do
    [[ "$(grep -Fc "started $new" "$(app_log "$dir")")" -gt "$starts" ]] && break
    sleep 1
  done
  if wait_for_log "$dir" "update refused (Older)" 180; then
    sleep 3
    stop_everything
    local now
    now="$(installed_version)"
    if [[ "$now" == "$new" ]]; then
      report older ok "a feed numbered below the accepted one was refused; still $new"
    else
      report older FAILED "refused, but $now is installed"
    fi
  else
    report older FAILED "the app never refused the older feed"
    show_log install
  fi
  stop_everything
}

for case in $cases; do
  echo "=== $case ==="
  case "$case" in
    wrong-key | wrong-team) refusal_case "$case" NotTrusted ;;
    tampered-payload) refusal_case "$case" Damaged ;;
    install) install_case ;;
    older) older_case ;;
    *) echo "unknown case: $case" >&2; exit 2 ;;
  esac
done

echo
echo "results ($os):"
cat "$work/results.txt"
[[ "$failures" -eq 0 ]]
