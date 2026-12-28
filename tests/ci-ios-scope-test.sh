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

core=crates/core/src
check true ios/ArchcarKit/Sources/ArchcarKit/Transport.swift
check true README.md ios/project.yml
check true model-corpus.json
check true .github/workflows/ci.yml
check true "$core/archcar/protocol.rs"
check true "$core/archcar/transport.rs"
# Types the message format is made of: named with crate::, crate::archcar::
# and super::, and in a folder.
check true "$core/provider_interactions.rs"
check true "$core/archcar/harness_contract.rs"
check true "$core/archcar/access.rs"
check true "$core/workspace/anything.rs"

# The service the live tests run.
check true "$core/archcar/server.rs"
check true "$core/archcar/session.rs"
check true crates/archcar/src/main.rs
check true Cargo.lock

check false ios/README.md docs/api.md
check false "$core/redaction.rs" crates/cli/src/main.rs
check false crates/rune-desktop/src/main.rs
# Only a whole name counts.
check false "$core/workspace_other.rs"
check false ""

# When the format cannot be read this way, the job runs.
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
export IOS_SCOPE_SOURCE="$work"
check true docs/api.md
mkdir "$work/archcar"
echo 'use crate::{one, two};' > "$work/archcar/protocol.rs"
check true docs/api.md

[ "$failures" = 0 ] && echo "ci-ios-scope: all checks passed"
exit "$failures"
