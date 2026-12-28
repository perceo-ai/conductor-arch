#!/usr/bin/env bash
# Whether a pull request can affect the iOS app: prints `true` or `false`.
# Reads the changed paths from standard input, one per line. Used by ci.yml.
#
# The app talks to the service in the format of archcar/protocol.rs, which is
# made of types from many modules. They are read from that file, so a module
# that joins the format cannot be forgotten here. When in doubt it says true.
set -euo pipefail

src="${IOS_SCOPE_SOURCE:-crates/core/src}"
protocol="$src/archcar/protocol.rs"

# A list in braces, `use crate::{a, b}`, is not taken apart below.
if [ ! -f "$protocol" ] || grep -qE '(crate|super)::(archcar::)?\{' "$protocol"; then
  echo true
  exit 0
fi

wanted=(
  "$src/archcar/protocol"
  # How the app connects and what it is then allowed to do.
  "$src/archcar/transport"
  "$src/archcar/remote"
  # The app's live tests run the real service.
  "$src/archcar/server"
  "$src/archcar/session"
)
while IFS= read -r module; do
  module="${module/#super::/archcar::}"
  module="${module#crate::}"
  [ "$module" = archcar ] || wanted+=("$src/${module//:://}")
done < <(grep -oE 'crate::(archcar::)?[a-z_]+|super::[a-z_]+' "$protocol" | sort -u)

while IFS= read -r path; do
  case "$path" in
    *.md) continue ;;
    # The app, the model list it is partly generated from, a file its tests
    # read, the service its live tests run, and the job itself. The command line
    # tool and the rest of the core are left out: a break there that only the
    # live tests notice shows on main.
    ios/* | crates/archcar/* | Cargo.lock | model-corpus.json | scripts/generate-model-corpus.mjs | \
      crates/core/tests/fixtures/model_labels.json | \
      .github/workflows/ci.yml | scripts/ci-ios-scope.sh)
      echo true
      exit 0
      ;;
  esac
  for module in "${wanted[@]}"; do
    case "$path" in
      "$module.rs" | "$module"/*)
        echo true
        exit 0
        ;;
    esac
  done
done
echo false
