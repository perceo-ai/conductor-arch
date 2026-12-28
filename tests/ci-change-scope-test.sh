#!/usr/bin/env bash
# Tests scripts/ci-change-scope.sh. Run from the repository root.
set -euo pipefail

failures=0
check() { # everything, docs or rune, then the changed paths
  local wanted="$1" out got=everything
  shift
  out="$(printf '%s\n' "$@" | scripts/ci-change-scope.sh)"
  # The same order as in ci.yml.
  if grep -qx docs_only=true <<<"$out"; then got=docs; elif grep -qx rune_only=true <<<"$out"; then got=rune; fi
  if [ "$got" != "$wanted" ]; then
    echo "FAIL: wanted $wanted, got $got for: $*" >&2
    failures=1
  fi
}

check docs README.md
check docs docs/api.md
check docs docs/guides/cli.md progress.md claude/CLAUDE.md
check rune crates/rune-desktop/src/app.rs
check rune crates/rune-desktop/src/app.rs docs/api.md
# Read by the desktop app's tests.
check rune crates/rune-desktop/src/screens/workspace/chat/tests/markdown_fixture.md
check rune docs/rune/PARITY.md
check rune docs/rune/WP-30-CHECKLIST.md
# Compiled into a test of the service.
check everything docs/access-levels.md
check everything docs/access-levels.md crates/rune-desktop/src/app.rs
# Notes next to code count as code.
check everything packaging/README.md
check everything crates/core/tests/fixtures/pty_corpus/README.md
check everything crates/cli/prompt.md
check everything scripts/notes.md
check everything tests/notes.md
check everything .github/pull_request_template.md
check everything ios/README.md
# Code, packaging, workflows, and what is not known.
check everything crates/core/src/workspace.rs
check everything crates/rune-desktop/src/app.rs crates/core/src/workspace.rs
check everything docs/api.md crates/cli/src/main.rs
check everything crates/rune-desktop-tools/src/main.rs
check everything .github/workflows/ci.yml
check everything packaging/aur/PKGBUILD
check everything Cargo.lock
check everything nfpm.yaml
check everything something-new
check everything ""

if [ "$failures" -ne 0 ]; then exit 1; fi
echo "change scope: ok"
