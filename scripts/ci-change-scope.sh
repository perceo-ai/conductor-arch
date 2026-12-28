#!/usr/bin/env bash
# What kind of change this is: prints docs_changed, docs_only and rune_only as
# `name=true` or `name=false`. Reads the changed paths from standard input, one
# per line. Used by ci.yml, which skips the Linux and Windows jobs when a change
# is only docs or only the Rune desktop app. A path that is not known to be one
# of these runs everything, and so does an empty list.
set -euo pipefail

seen=false
docs_changed=false
docs_only=true
rune_only=true
while IFS= read -r path; do
  [ -n "$path" ] || continue
  seen=true
  case "$path" in
    # A test of the service compiles this one in.
    docs/access-levels.md)
      docs_changed=true
      docs_only=false
      rune_only=false
      ;;
    # `tests/quality/parity_checklist.rs` in the Rune desktop job checks the
    # checklist against PARITY.md and against the tests it cites.
    docs/rune/WP-30-CHECKLIST.md | docs/rune/PARITY.md)
      docs_changed=true
      docs_only=false
      ;;
    crates/rune-desktop/*)
      docs_only=false
      ;;
    # Whatever lies here is code, also when it ends in .md.
    crates/* | ios/* | packaging/* | scripts/* | tests/* | .github/*)
      docs_only=false
      rune_only=false
      ;;
    *.md | docs/*)
      docs_changed=true
      ;;
    *)
      docs_only=false
      rune_only=false
      ;;
  esac
done
if [ "$seen" = false ]; then
  docs_only=false
  rune_only=false
fi
echo "docs_changed=$docs_changed"
echo "docs_only=$docs_only"
echo "rune_only=$rune_only"
