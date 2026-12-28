#!/usr/bin/env bash
# Runs one step of packaging the macOS app: says what it does, gives up after a
# set time, and says why it failed.
#
# `rune bundle` calls codesign, ditto, xcrun and hdiutil without a word, so a
# hang looked the same whatever caused it. rune-package.sh puts this script in
# front of them on PATH, under their names.
#
# Prints file names, times and Apple's submission id. No identity, account,
# team or keychain profile: what a failed program says is cleaned first.
set -uo pipefail

tool="$(basename "$0")"
real="${RUNE_STEP_TOOLS:-/usr/bin}/$tool"
# Without this script in front, for whatever the program itself starts.
PATH="${RUNE_STEP_PATH:-$PATH}"
output="$(mktemp)"
trap 'rm -f "$output"' EXIT

# `rune bundle` keeps what its programs print to itself. Descriptor 3 is the
# log of rune-package.sh.
{ : >&3; } 2>/dev/null || exec 3>&2
say() { echo "$(date -u +%T) $*" >&3; }

clean() {
  sed -E -e 's/[^[:space:]"<]+@[^[:space:]">]+/[account]/g' \
    -e 's/(Developer ID [A-Za-z]+: ).*/\1[identity]/' \
    -e 's/(^|[^A-Z0-9])[A-Z0-9]{10}($|[^A-Z0-9])/\1[team]\2/g' "$output" |
    if [[ -n "${APPLE_NOTARY_PROFILE:-}" ]]; then
      sed "s/$APPLE_NOTARY_PROFILE/[profile]/g"
    else
      cat
    fi
}

# run <what it does> <minutes> <program and arguments>
run() {
  local what="$1" limit="${RUNE_STEP_SECONDS:-$(($2 * 60))}" started=$SECONDS code=0
  shift 2
  say "$what"
  # macOS has no `timeout`. The alarm stays with the program that replaces perl.
  perl -e 'alarm shift; exec @ARGV or exit 127' "$limit" "$@" >"$output" 2>&1 || code=$?
  if [[ $code = 0 ]]; then
    say "  done after $((SECONDS - started)) s"
    return
  fi
  if [[ $code = 142 ]]; then # 128 + SIGALRM
    echo "gave up after $limit s: $what" >&2
    say "  GAVE UP after $limit s"
  else
    say "  FAILED after $((SECONDS - started)) s"
  fi
  clean >&2
  return "$code"
}

file="$(basename "${!#}")"
case "$tool ${1:-}" in
  "xcrun notarytool")
    # notarytool submit <file> --wait <how to sign in>
    [[ "${2:-}" = submit && "${4:-}" = --wait ]] || { echo "unexpected call of notarytool" >&2; exit 2; }
    file="$(basename "$3")"
    run "send $file to Apple" 15 "$real" notarytool submit "$3" "${@:5}" || exit
    # However Apple words it: the first thing that looks like a submission id.
    id="$(grep -oiE '[0-9a-f]{8}(-[0-9a-f]{4}){3}-[0-9a-f]{12}' "$output" | head -n 1)"
    [[ -n "$id" ]] || { echo "Apple gave no submission id for $file" >&2; clean >&2; exit 1; }
    say "  Apple received it, submission $id"
    run "wait for Apple to notarize $file" 30 "$real" notarytool wait "$id" "${@:5}" || exit
    status="$(sed -nE 's/^ *status: (.*)$/\1/p' "$output" | tail -n 1)"
    say "  Apple says: ${status:-nothing readable}"
    # Without a readable status go on: stapling fails if there is no ticket.
    [[ "${status:-Accepted}" = Accepted ]] || { echo "Apple did not accept $file, submission $id: $status" >&2; exit 1; }
    ;;
  "xcrun stapler") run "staple Apple's ticket to $file" 10 "$real" "$@" ;;
  "xcrun "*) run "xcrun ${1:-}" 10 "$real" "$@" ;;
  "codesign "*) run "sign $file" 10 "$real" "$@" ;;
  "ditto "*) run "pack $file" 10 "$real" "$@" ;;
  "hdiutil "*) run "make $file" 10 "$real" "$@" ;;
  *) echo "no such step: $tool" >&2; exit 2 ;;
esac
