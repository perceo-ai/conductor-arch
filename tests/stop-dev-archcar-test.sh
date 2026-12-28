#!/usr/bin/env bash
# scripts/stop-dev-archcar.sh stops the service its log names, and no other.
#
# This starts and stops processes, so it runs on a build machine only.
set -euo pipefail
if [[ -z "${GITHUB_ACTIONS:-}" ]]; then
  echo "skipped: this test starts and stops processes; it runs on GitHub" >&2
  exit 0
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT
fail() { echo "$1" >&2; exit 1; }

export ARCHDUCTOR_ARCHCAR_BIN="$work/archcar" ARCHDUCTOR_DEV_INSTANCE=test XDG_STATE_HOME="$work/state"
logs="$XDG_STATE_HOME/archductor/logs"
mkdir -p "$logs"
stop() { "$root/scripts/stop-dev-archcar.sh" "$@"; }
running() { [[ $'\n'"$(jobs -pr)"$'\n' == *$'\n'"$1"$'\n'* ]]; }

# Each ends by itself, should this test be cut off.
(exec -a "$work/archcar" sleep 120) & named=$!
(exec -a "$work/archcar" sleep 120) & unnamed=$!
(exec -a "$work/something-else" sleep 120) & other=$!
sleep 1
log_line() { echo "2026-12-28T19:00:00Z  INFO archcar: archcar logger initialized pid=$1 log_path=$logs/archcar.log"; }

[[ "$(stop)" == *"names no running dev archcar"* ]] || fail "there was no log to read a number from"
{ log_line "$named"; log_line "$other"; } >"$logs/archcar.log"
[[ "$(stop --dry-run)" == "Would stop branch dev archcar pid(s): $named" ]] || fail "it would stop the wrong ones"
running "$named" || fail "a dry run stopped it"
stop
sleep 1
if running "$named"; then fail "the one in the log is still running"; fi
running "$unnamed" || fail "it stopped one that its log does not name"
running "$other" || fail "it stopped another program that has a number from the log"
[[ "$(stop)" == *"names no running dev archcar"* ]] || fail "nothing was left to stop"
if XDG_STATE_HOME="" stop 2>/dev/null; then fail "it went on without a state folder"; fi

kill "$unnamed" "$other"
echo "stop dev archcar: ok"
