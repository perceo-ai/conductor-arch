#!/usr/bin/env bash
# Tests scripts/rune-macos-step.sh with stand-ins for Apple's programs. Run
# from the repository root.
set -euo pipefail

work="$(mktemp -d)"
trap 'rm -rf "${work:?}"' EXIT
mkdir "$work/real" "$work/steps"
id=01234567-89ab-cdef-0123-456789abcdef

# What each program does is in $work/plan: fail, hang, invalid, noid, nostatus,
# otherwords.
# A program that is not in there works.
cat > "$work/real/tool" <<FAKE
#!/usr/bin/env bash
echo "\$(basename "\$0") \$*" >> "$work/calls"
what="\$(basename "\$0")"
[ "\$what" != xcrun ] || what="\$1"
[ "\$what" != notarytool ] || what="\$2"
plan="\$(sed -n "s/^\$what //p" "$work/plan")"
case "\$plan" in
  hang) exec sleep 30 ;;
  fail)
    echo "error for me@example.com, team (ABCDE12345), profile my-profile"
    echo "Developer ID Application: Some Body (ABCDE12345): no identity found"
    exit 65 ;;
esac
case "\$what" in
  submit) [ "\$plan" != otherwords ] || { echo "Accepted your file as {\"id\":\"$id\"}, thanks"; exit; }
    [ "\$plan" = noid ] || printf 'Submission ID received\n  id: $id\n' ;;
  wait) case "\$plan" in invalid) echo "  status: Invalid" ;; nostatus) ;; *) echo "  status: Accepted" ;; esac ;;
esac
FAKE
chmod +x "$work/real/tool"
for tool in codesign ditto xcrun hdiutil; do
  ln -s tool "$work/real/$tool"
  ln -s "$PWD/scripts/rune-macos-step.sh" "$work/steps/$tool"
done

failures=0
check() { # name, wanted exit code, plan, wanted in the log or errors, program...
  local name="$1" code="$2" plan="$3" wanted="$4" got=0 from=$SECONDS
  shift 4
  printf '%s\n' "$plan" > "$work/plan"
  : > "$work/calls"
  RUNE_STEP_TOOLS="$work/real" RUNE_STEP_SECONDS=4 APPLE_NOTARY_PROFILE=my-profile \
    "$work/steps/$1" "${@:2}" 3> "$work/log" > "$work/out" 2> "$work/err" || got=$?
  if [ "$got" != "$code" ] || ! grep -qF "$wanted" "$work/log" "$work/err" ||
    [ -s "$work/out" ] || [ $((SECONDS - from)) -gt 15 ] ||
    grep -qE 'example\.com|ABCDE12345|my-profile|Some Body' "$work/log" "$work/err"; then
    echo "FAIL: $name (exit $got)" >&2
    cat "$work/log" "$work/err" >&2
    failures=1
  fi
}
notarize=(xcrun notarytool submit /tmp/a/App.zip --wait --keychain-profile my-profile)

check "signs" 0 "" "sign App.app" codesign --force --sign "Developer ID Application: Some Body (ABCDE12345)" /tmp/a/App.app
grep -qx 'codesign --force --sign Developer ID Application: Some Body (ABCDE12345) /tmp/a/App.app' "$work/calls" ||
  { echo "FAIL: the program did not get its arguments" >&2; failures=1; }
check "a failure is said and cleaned" 65 "codesign fail" "Developer ID Application: [identity]" codesign --sign x App.app
check "a hang while signing" 142 "codesign hang" "gave up after 4 s: sign App.app" codesign --sign x App.app
check "packs" 0 "" "pack App.zip" ditto -c -k App.app App.zip
check "makes the image" 0 "" "make App.dmg" hdiutil create -srcfolder App.app App.dmg
check "staples" 0 "" "staple Apple's ticket to App.app" xcrun stapler staple App.app
check "notarizes" 0 "" "Apple says: Accepted" "${notarize[@]}"
printf 'xcrun notarytool %s --keychain-profile my-profile\n' "submit /tmp/a/App.zip" "wait $id" |
  cmp -s - "$work/calls" || { echo "FAIL: notarytool was called differently" >&2; failures=1; }
check "a hang while sending" 142 "submit hang" "gave up after 4 s: send App.zip to Apple" "${notarize[@]}"
check "a hang while waiting names the submission" 142 "wait hang" "Apple received it, submission $id" "${notarize[@]}"
check "Apple says no" 1 "wait invalid" "Apple did not accept App.zip" "${notarize[@]}"
check "no readable status" 0 "wait nostatus" "Apple says: nothing readable" "${notarize[@]}"
check "an id in other words" 0 "submit otherwords" "Apple received it, submission $id" "${notarize[@]}"
check "no submission id" 1 "submit noid" "Apple gave no submission id" "${notarize[@]}"
check "sending fails" 65 "submit fail" "FAILED after" "${notarize[@]}"

[ "$failures" = 0 ] && echo "rune-macos-step: all checks passed"
exit "$failures"
