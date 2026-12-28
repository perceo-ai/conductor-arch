#!/usr/bin/env bash
# Gets the Mac package for a release: starts the Rune Mac Package workflow (or
# finds the run this release already started), waits for it, and reruns it when
# GitHub had no Mac machine for it. Prints progress; writes `run_id` to
# GITHUB_OUTPUT. Used by rune-release.yml.
#
# GitHub cancels a job that got no machine within 15 minutes, and does not try
# again by itself. Only that is rerun. Anything else ends this with an error.
set -euo pipefail

: "${GH_REPO:?}" "${VERSION:?}" "${REF:?}" "${SHA:?}" "${RELEASE_RUN:?}"
workflow=rune-mac-package.yml
title="Mac package $VERSION for run $RELEASE_RUN"
reruns_left="${MAX_RERUNS:-20}"
pause="${POLL_SECONDS:-30}"

fail() {
  echo "::error title=No Mac package::$1" >&2
  exit 1
}

find_run() {
  gh run list --workflow "$workflow" --commit "$SHA" --event workflow_dispatch \
    --json databaseId,displayTitle \
    --jq "[.[] | select(.displayTitle == \"$title\")][0].databaseId // empty"
}

# Prints a reason when a job of the run ended badly for anything but a missing
# machine. Fails when GitHub could not be asked.
real_failure() {
  local id conclusion runner steps name notes jobs
  jobs="$(gh api "repos/$GH_REPO/actions/runs/$1/jobs" --jq '.jobs[]
    | select(.status == "completed" and .conclusion != "success" and .conclusion != "skipped")
    | [.id, .conclusion, .runner_id // 0, (.steps | length), .name] | @tsv')" || return 1
  [ -n "$jobs" ] || {
    echo "the run failed without a failed job"
    return
  }
  while IFS=$'\t' read -r id conclusion runner steps name; do
    notes="$(gh api "repos/$GH_REPO/check-runs/$id/annotations" --jq '.[].message')" ||
      return 1
    if [ "$conclusion" != cancelled ] || [ "$runner" != 0 ] || [ "$steps" != 0 ] ||
      ! grep -q 'not acquired by Runner' <<< "$notes"; then
      echo "$name ended as $conclusion"
      return
    fi
  done <<< "$jobs"
}

run="$(find_run)"
if [ -n "$run" ]; then
  echo "found the Mac package run $run"
  found=true
else
  found=false
  gh workflow run "$workflow" --ref "$REF" -f "version=$VERSION" -f "release_run=$RELEASE_RUN"
  for _ in $(seq 20); do
    sleep "$pause"
    run="$(find_run)" || run=""
    [ -z "$run" ] || break
  done
  [ -n "$run" ] || fail "the workflow $workflow did not start on $SHA"
  echo "started the Mac package run $run"
fi

seen_attempt=0
while :; do
  # One failed look at GitHub is not a failed package.
  if ! state="$(gh run view "$run" --json status,conclusion,attempt \
    --jq '[.status, .conclusion, (.attempt | tostring)] | join(" ")')"; then
    echo "could not read the run, trying again"
    sleep "$pause"
    continue
  fi
  status="${state%% *}"
  attempt="${state##* }"
  conclusion="${state#* }"
  conclusion="${conclusion%% *}"

  # A rerun shows its old result for a moment.
  if [ "$status" = completed ] && [ "$attempt" -gt "$seen_attempt" ]; then
    if [ "$conclusion" = success ]; then
      echo "the Mac package is ready (attempt $attempt)"
      echo "run_id=$run" >> "$GITHUB_OUTPUT"
      exit 0
    fi
    if ! reason="$(real_failure "$run")"; then
      echo "could not read why it ended, trying again"
      sleep "$pause"
      continue
    fi
    # Whoever reruns a failed release wants the Mac package tried again.
    if [ -n "$reason" ] && [ "$found" = false ]; then
      fail "$reason, see run $run"
    fi
    [ "$reruns_left" -gt 0 ] || fail "GitHub had no Mac machine, attempt $attempt, see run $run"
    reruns_left=$((reruns_left - 1))
    echo "attempt $attempt: ${reason:-GitHub had no Mac machine}; running it again"
    if gh run rerun "$run" --failed; then
      seen_attempt="$attempt"
      found=false
    fi
  fi
  sleep "$pause"
done
