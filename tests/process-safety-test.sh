#!/usr/bin/env bash
# What scripts/check-process-safety.sh refuses and what it lets through.
# Nothing here is run, only read.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT
failures=0

expect() { # refused or allowed, file name, contents
  local got=allowed
  printf '%s\n' "$3" >"$work/$2"
  "$root/scripts/check-process-safety.sh" "$work/$2" >/dev/null 2>&1 || got=refused
  if [[ "$got" != "$1" ]]; then
    echo "expected $1, got $got: $2: $3" >&2
    failures=$((failures + 1))
  fi
}
strict='set -euo pipefail'

expect refused a.sh "$strict"$'\npkill -f "$pattern"'
expect refused a.sh "$strict"$'\nkillall archcar'
expect refused a.sh "$strict"$'\nkill $(pgrep -f archcar)'
expect refused a.sh "$strict"$'\nkill $(lsof -t "$socket")'
expect refused a.sh "$strict"$'\nps aux | grep "$S/" | awk "{print \\$2}" | xargs kill -9'
expect refused a.sh "$strict"$'\ndone < <(ps -axo pid=,args=)'
expect refused a.sh "$strict"$'\nps -ef'
expect refused a.sh "$strict"$'\ntaskkill //F //IM archcar.exe'
expect refused a.sh $'set -u\nkill "$server"'
expect refused a.sh $'trap \'kill "$server"\' EXIT'
expect refused a.sh "$strict"$'\nrm -rf "$work"'
expect refused a.sh "$strict"$'\nrm -fr "${work}/out"'
expect refused a.sh "$strict"$'\nrm -r "${work:?}" "$other"'
expect refused a.yml $'      run: |\n          rm -rf "$BUNDLE"'
expect refused Makefile $'clean:\n\tpkill archcar'
expect refused a.mjs 'spawnSync("lsof", ["-t", socket]);'
expect refused a.mjs 'spawnSync("ps", ["-axo", "pid=,args="]);'
expect refused a.sh "$strict"$'\nkill $(pidof archcar)'
expect refused a.sh "$strict"$'\nps -o pid= -A'
expect refused a.sh "$strict"$'\nkill $(ps -u me -o pid=)'
expect refused a.sh "$strict"$'\nps ux'
expect refused a.sh "$strict"$'\nkill -9 -1'
expect refused a.sh "$strict"$'\nkill -TERM -- -1'
expect refused a.sh "$strict"$'\nrm -f -r "$x"'
expect refused a.sh "$strict"$'\nrm --recursive "$x"'
expect refused a.sh "$strict"$'\nrm "$x" -rf'
expect refused a.sh "$strict"$'\nfind "$x" -delete'
expect refused a.sh "$strict"$'\nfind "$x" -name out -exec rm {} +'
expect refused a.rs 'let _ = Command::new("pkill").arg("archcar").status();'

expect allowed a.sh "$strict"$'\nserver=$!\nkill "$server"'
expect allowed a.sh "$strict"$'\nps -ww -o args= -p "$server"'
expect allowed a.mjs 'spawnSync("ps", ["-o", "cputime=", "-p", String(pid)]);'
expect allowed a.sh "$strict"$'\nkill -1 "$server"\nkill -TERM -- "-$group"'
expect allowed a.sh "$strict"$'\nfind "$x" -name out\nfind "${x:?}" -delete'
expect allowed a.sh "$strict"$'\ntaskkill //F //PID "$number"'
expect allowed a.sh "$strict"$'\nrm -rf "${work:?}"; mkdir "$work"'
expect allowed a.sh "$strict"$'\nrm -f "$file"\nrm -rf build'
expect allowed a.sh $'# never pkill here'
expect allowed a.sh $'echo "skills and killed"'
expect allowed a.rs 'let _ = Command::new("kill").arg(child.id().to_string()).status();'
expect allowed notes.md 'pkill archcar'

if [[ "$failures" -ne 0 ]]; then exit 1; fi
echo "process safety check: ok"
