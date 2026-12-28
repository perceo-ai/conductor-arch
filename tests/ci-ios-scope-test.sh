#!/usr/bin/env bash
# Tests scripts/ci-ios-scope.sh. Run from the repository root.
set -euo pipefail

failures=0
check() { # wanted, then the changed paths
  local wanted="$1" got
  shift
  got="$(printf '%s\n' "$@" | scripts/ci-ios-scope.sh)"
  if [ "$got" != "$wanted" ]; then
    echo "FAIL: wanted $wanted, got $got for: $*" >&2
    failures=1
  fi
}

# The app, the service, what they build on, and the command line tool.
check true ios/ArchcarKit/Sources/ArchcarKit/Transport.swift
check true crates/core/src/archcar/server.rs
check true crates/core/src/archcar/protocol.rs
check true crates/core/src/redaction.rs
check true crates/archcar/src/main.rs
check true crates/cli/src/main.rs
check true Cargo.lock
check true Cargo.toml
check true rust-toolchain.toml
check true model-corpus.json
# Exceptions inside folders that otherwise do not count.
check true .github/workflows/ci.yml
check true scripts/ci-ios-scope.sh
check true scripts/generate-model-corpus.mjs
check true docs/access-levels.md
# A test of the app reads it.
check true archive/desktop/src/lib/models.ts
# One path that counts is enough, wherever it stands.
check true README.md crates/core/src/lib.rs docs/api.md
# What nobody has listed, and a change that could not be read.
check true something-new.txt
check true crates/something-new/src/lib.rs
check true crates/core/README.md
check true ""

check false crates/rune-desktop/src/main.rs crates/rune-desktop/Cargo.lock
check false README.md progress.md docs/rune/UPDATES.md
check false .github/workflows/rune-release.yml scripts/mac-package.sh tests/mac-package-test.sh
check false packaging/anything nfpm.yaml

[ "$failures" = 0 ] && echo "ci-ios-scope: all checks passed"
exit "$failures"
