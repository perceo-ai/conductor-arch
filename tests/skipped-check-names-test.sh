#!/usr/bin/env bash
# The stand-in for the skipped "Linux GTK" checks in ci.yml names the same
# families as the real job, and never runs beside it.
set -euo pipefail

workflow="${1:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)/.github/workflows/ci.yml}"
fail() { echo "$1" >&2; exit 1; }
job() { # job id -> its lines
  awk -v id="  $1:" '$0 == id { on = 1; next } on && /^  [a-z]/ { exit } on' "$workflow"
}

real="$(job linux-distros)"
stand_in="$(job linux-distros-not-needed)"
real_families="$(sed -n 's/^ *- family: //p' <<<"$real" | sort)"
stand_in_families="$(sed -n 's/^ *family: \[\(.*\)\]$/\1/p' <<<"$stand_in" | tr -d ' ' | tr ',' '\n' | sort)"

[[ -n "$real_families" ]] || fail "found no families in linux-distros"
[[ "$real_families" == "$stand_in_families" ]] || fail "the two jobs name different families"
[[ "$(grep '^    name:' <<<"$real")" == "$(grep '^    name:' <<<"$stand_in")" ]] || fail "the two jobs have different names"
grep -qx "    if: needs.preflight.outputs.run_rust == 'true'" <<<"$real" || fail "linux-distros has another condition"
grep -qx "    if: needs.preflight.outputs.run_rust == 'false'" <<<"$stand_in" || fail "the stand-in is not the opposite of linux-distros"
echo "skipped check names: ok"
