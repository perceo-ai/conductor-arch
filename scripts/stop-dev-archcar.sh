#!/usr/bin/env bash
# Stop the background service `make desktop-dev` started for this checkout.
#
# Run through scripts/dev-instance-env.sh, which names the binary and the
# branch's own state folder. The service writes its process number to its log
# in that folder when it starts. Only those numbers are considered, and only
# one that still runs this checkout's binary is stopped.
set -euo pipefail

dry_run=0
if [[ "${1:-}" == "--dry-run" ]]; then
  dry_run=1
fi

bin="${ARCHDUCTOR_ARCHCAR_BIN:-}"
if [[ -z "$bin" ]]; then
  echo "ARCHDUCTOR_ARCHCAR_BIN is not set; no dev archcar to stop."
  exit 0
fi
state="${XDG_STATE_HOME:-}"
if [[ -z "$state" || -z "${ARCHDUCTOR_DEV_INSTANCE:-}" ]]; then
  echo "Run this through scripts/dev-instance-env.sh: it says which archcar is this branch's." >&2
  exit 2
fi

is_dev_archcar() { # process number
  local args
  args="$(ps -ww -o args= -p "$1" || true)"
  [[ "$args" == "$bin" || "$args" == "$bin "* ]]
}

pids=()
for log in "$state"/archductor/logs/archcar.log*; do
  [[ -f "$log" ]] || continue
  while IFS= read -r pid; do
    if is_dev_archcar "$pid"; then pids+=("$pid"); fi
  done < <(sed -n 's/.*archcar logger initialized pid=\([1-9][0-9]*\).*/\1/p' "$log" | sort -un)
done

if [[ "${#pids[@]}" -eq 0 ]]; then
  echo "The log of this branch names no running dev archcar for $bin."
  exit 0
fi

if [[ "$dry_run" -eq 1 ]]; then
  echo "Would stop branch dev archcar pid(s): ${pids[*]}"
  exit 0
fi

echo "Stopping branch dev archcar pid(s): ${pids[*]}"
for pid in "${pids[@]}"; do
  kill "$pid" 2>/dev/null || true
done

for _ in {1..20}; do
  alive=()
  for pid in "${pids[@]}"; do
    if is_dev_archcar "$pid"; then alive+=("$pid"); fi
  done
  if [[ "${#alive[@]}" -eq 0 ]]; then
    exit 0
  fi
  sleep 0.1
done

echo "Timed out waiting for branch dev archcar pid(s) to stop: ${alive[*]}" >&2
exit 1
