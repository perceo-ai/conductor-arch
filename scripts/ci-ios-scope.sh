#!/usr/bin/env bash
# Whether a pull request can reach the iPhone app: prints `true` or `false`.
# Reads the changed paths from standard input, one per line. Used by ci.yml.
#
# The iOS job builds the app and runs it against the real service and command
# line tool, so nearly everything counts. Only what is listed here cannot reach
# the phone. A path that is not listed runs the job.
set -euo pipefail

seen=false
while IFS= read -r path; do
  [ -n "$path" ] || continue
  seen=true
  case "$path" in
    # Listed below, but the job, the app or the service uses them.
    .github/workflows/ci.yml | scripts/ci-ios-scope.sh | \
      scripts/generate-model-corpus.mjs | docs/access-levels.md)
      echo true
      exit 0
      ;;
    # The desktop app is a Cargo workspace of its own. The old one in archive/ is
    # not listed: a test of the app reads its model table.
    crates/rune-desktop/*) ;;
    docs/* | claude/* | qa-evidence/* | brag-output/* | LICENSE) ;;
    .github/* | scripts/* | tests/* | packaging/* | nfpm.yaml | flake.nix | flake.lock) ;;
    */*)
      echo true
      exit 0
      ;;
    # Notes in the top folder.
    *.md) ;;
    *)
      echo true
      exit 0
      ;;
  esac
done
# No path at all means the change could not be read.
[ "$seen" = true ] && echo false || echo true
