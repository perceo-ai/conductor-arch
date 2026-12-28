#!/usr/bin/env bash
# Tests scripts/mac-package.sh against a stand-in for gh. Run from the
# repository root.
set -euo pipefail

work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT
mkdir "$work/bin"
# Each line of $work/plan is how one attempt ends: ok, nomac, broken, stopped,
# refused (GitHub does not say why).
cat > "$work/bin/gh" <<'FAKE'
#!/usr/bin/env bash
set -euo pipefail
echo "$*" >> "$W/calls"
attempt="$(cat "$W/attempt")"
result="$(sed -n "${attempt}p" "$W/plan")"
case "$1 $2" in
  "run list") [ ! -e "$W/started" ] || echo 77 ;;
  "workflow run") touch "$W/started" ;;
  "run rerun") echo $((attempt + 1)) > "$W/attempt" ;;
  "run view")
    # Every attempt is seen running once before it ends; one look fails.
    if [ ! -e "$W/looked$attempt" ]; then
      touch "$W/looked$attempt"
      [ "$attempt" != 1 ] || exit 1
      echo "in_progress  $attempt"
    elif [ "$result" = ok ]; then echo "completed success $attempt"
    else echo "completed cancelled $attempt"; fi ;;
  "api repos/o/r/actions/runs/77/jobs")
    # The first question gets no answer.
    if [ ! -e "$W/asked" ]; then
      touch "$W/asked"
      exit 1
    fi
    case "$result" in
      nomac | refused) printf '5\tcancelled\t0\t0\tPackage\n' ;;
      stopped) printf '5\tcancelled\t0\t0\tPackage\n' ;;
      broken) printf '5\tfailure\t9\t12\tPackage\n' ;;
    esac ;;
  "api repos/o/r/check-runs/5/annotations")
    [ "$result" != refused ] || exit 1
    if [ "$result" = nomac ]; then
      echo "The job was not acquired by Runner of type hosted even after multiple attempts"
    fi ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
FAKE
chmod +x "$work/bin/gh"

failures=0
check() { # name, wanted exit code, wanted reruns, already started?, attempts...
  local name="$1" code="$2" reruns="$3" started="$4" got=0 count
  shift 4
  rm -f "$work"/{calls,output,started,asked,looked*}
  printf '%s\n' "$@" > "$work/plan"
  echo 1 > "$work/attempt"
  touch "$work/output" "$work/calls"
  [ "$started" = no ] || touch "$work/started"
  W="$work" PATH="$work/bin:$PATH" GITHUB_OUTPUT="$work/output" GH_REPO=o/r VERSION=1.2.3 \
    REF=v1.2.3 SHA=abc RELEASE_RUN=5 MAX_RERUNS=3 MAX_UNREAD=3 POLL_SECONDS=0 \
    scripts/mac-package.sh > "$work/log" 2>&1 || got=$?
  count="$(grep -c '^run rerun 77 --failed$' "$work/calls" || true)"
  if [ "$got" != "$code" ] || [ "$count" != "$reruns" ] ||
    { [ "$code" = 0 ] && ! grep -qx 'run_id=77' "$work/output"; } ||
    { [ "$started" = yes ] && grep -q '^workflow run' "$work/calls"; }; then
    echo "FAIL: $name (exit $got, $count reruns)" >&2
    cat "$work/log" >&2
    failures=1
  fi
}

check "works at once" 0 0 no ok
check "no machine twice, then works" 0 2 no nomac nomac ok
check "GitHub never says why" 1 0 no refused ok
check "never a machine" 1 3 no nomac nomac nomac nomac
check "a real failure is not rerun" 1 0 no broken ok
check "nor one after a missing machine" 1 1 no nomac broken ok
check "nor a run someone stopped" 1 0 no stopped ok
check "a release run again uses its Mac package" 0 0 yes ok
check "and tries a failed one again" 0 1 yes broken ok
check "but only once" 1 1 yes broken broken ok

[ "$failures" = 0 ] && echo "mac-package: all checks passed"
exit "$failures"
