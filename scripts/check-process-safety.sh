#!/usr/bin/env bash
# Refuse scripts that could stop or delete something that is not theirs.
#
# A search for processes that comes out too wide, or a folder name that comes
# out empty, takes down other people's work. So:
#
#   - no process is found by name, pattern or open file: a script stops only
#     the process number it saved when it started that process, after checking
#     that it is still the same program;
#   - a script that stops a process starts with `set -euo pipefail`;
#   - `rm -r` on a variable is written `"${folder:?}"`, which ends the script
#     when the variable is empty.
#
# Usage:
#   scripts/check-process-safety.sh            every file in the repository
#   scripts/check-process-safety.sh FILE...    these files
#
# It reads files and nothing else. Comment lines are not looked at, and a
# command split over several lines can get past it.
set -euo pipefail

# Tools that find a process by something other than its number.
finders='pkill|killall|pgrep|pidof|lsof|fuser|Stop-Process'
edge='(^|[^[:alnum:]_-])'
by_search="$edge($finders)([^[:alnum:]_-]|\$)"
by_search+="|taskkill.*/IM"
by_search+="|xargs.*[[:space:]]kill"
# Every process this user may signal.
by_search+="|${edge}kill[[:space:]]+(-[[:alnum:]]+|-s[[:space:]]+[[:alnum:]]+|--)[[:space:]]+(--[[:space:]]+)?-1([^[:digit:]]|\$)"
# `ps` lists many processes unless it is asked about one number.
lists="${edge}ps[[:space:]]+-?[[:alpha:]]|[\"']ps[\"'],[[:space:]]*\\["
one_number="[[:space:]\"'](-p|--pid)([[:space:]\"'=]|\$)"
rust_by_search="Command::new\\(\"($finders)(\\.exe)?\"\\)|\"/IM\""
stops="(^|[[:space:]:;&|('\"])kill[[:space:]]"

found=0
refuse() { # file, "line:text" lines, reason
  local line
  while IFS= read -r line; do
    [[ -n "$line" ]] || continue
    echo "$1:$line" >&2
    echo "    $3" >&2
    found=1
  done <<<"$2"
}

code_lines() { # file -> "line:text" without comment lines
  grep -nvE '^[[:space:]]*(#|//|\*)' "$1" || true
}

unguarded_rm() { # "line:text" lines -> those that delete an unguarded variable
  local line rest
  local whole='[[:space:]](-[[:alpha:]]*[rR][[:alpha:]]*|--recursive)([[:space:]]|$)'
  local each='[[:space:]](-delete|-exec(dir)?[[:space:]]+rm)([[:space:]]|$)'
  while IFS= read -r line; do
    if [[ "$line" =~ (^|[^[:alnum:]_-])find([[:space:]].*) ]]; then
      rest="${BASH_REMATCH[2]%%[;&|]*}"
      if ! [[ "$rest" =~ $each ]]; then rest=""; fi
    elif [[ "$line" =~ (^|[^[:alnum:]_-])rm([[:space:]].*) ]]; then
      rest="${BASH_REMATCH[2]%%[;&|]*}"
      if ! [[ "$rest" =~ $whole ]]; then rest=""; fi
    else
      continue
    fi
    rest="$(sed -E 's/\$\{[A-Za-z_][A-Za-z0-9_]*:\?[^}]*\}//g' <<<"$rest")"
    if [[ "$rest" == *'$'* ]]; then echo "$line"; fi
  done <<<"$1"
}

check() { # file
  local lines
  case "$1" in
    # These two name what is refused.
    scripts/check-process-safety.sh | tests/process-safety-test.sh) return ;;
    *.rs)
      lines="$(grep -nE "$rust_by_search" "$1" || true)"
      refuse "$1" "$lines" "finds a process by name; use the number saved when it was started"
      return
      ;;
    *.sh | *.bash | *.mjs | *.cjs | *.js | *.py | *.yml | *.yaml | *Makefile | *Dockerfile* | *package.json) ;;
    *) return ;;
  esac
  lines="$(code_lines "$1")"
  refuse "$1" "$(grep -E "$by_search" <<<"$lines" || true)" \
    "searches for processes; use the number saved when it was started"
  refuse "$1" "$(grep -E "$lists" <<<"$lines" | grep -vE "$one_number" || true)" \
    "lists processes; ask \`ps -p\` about the number saved when it was started"
  refuse "$1" "$(unguarded_rm "$lines")" \
    'deletes a folder named by a variable; write "${folder:?}"'
  if [[ "$1" == *.sh || "$1" == *.bash ]] && ! grep -qE '^set -[A-Za-z]*eu[A-Za-z]*o pipefail' "$1"; then
    refuse "$1" "$(grep -E "$stops" <<<"$lines" || true)" \
      'stops a process without "set -euo pipefail"'
  fi
}

if [[ "$#" -gt 0 ]]; then
  for file in "$@"; do check "$file"; done
else
  cd "$(dirname "${BASH_SOURCE[0]}")/.."
  while IFS= read -r -d '' file; do
    if [[ -f "$file" ]]; then check "$file"; fi
  done < <(git ls-files -z)
fi

if [[ "$found" -ne 0 ]]; then
  echo "See the top of scripts/check-process-safety.sh for the rule." >&2
  exit 1
fi
echo "process safety: ok"
