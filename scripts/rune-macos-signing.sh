#!/usr/bin/env bash
# Get a CI Mac ready to sign and notarize the Rune desktop app: put the
# Developer ID certificate in a keychain of its own, and store the notary
# credentials as a keychain profile, which is the only form `rune bundle`
# takes them in.
#
# Usage, in a GitHub Actions step:
#   scripts/rune-macos-signing.sh
#
# Reads, and never prints:
#   MACOS_CERT_P12_BASE64             the Developer ID certificate, base64 .p12
#   MACOS_CERT_PASSWORD               its password
#   MACOS_APPLE_ID                    the Apple ID that notarizes
#   MACOS_APPLE_APP_SPECIFIC_PASSWORD its app-specific password
#   MACOS_APPLE_TEAM_ID               the team
#
# Its step outputs, `identity` and `notary_profile`, are what
# scripts/rune-package.sh reads as APPLE_SIGN_IDENTITY and
# APPLE_NOTARY_PROFILE.
set -euo pipefail

: "${MACOS_CERT_P12_BASE64:?signing needs the MACOS_CERT_P12_BASE64 secret}"
: "${MACOS_CERT_PASSWORD:?signing needs the MACOS_CERT_PASSWORD secret}"
: "${MACOS_APPLE_ID:?notarizing needs the APPLE_ID secret}"
: "${MACOS_APPLE_APP_SPECIFIC_PASSWORD:?notarizing needs the APPLE_APP_SPECIFIC_PASSWORD secret}"
: "${MACOS_APPLE_TEAM_ID:?notarizing needs the APPLE_TEAM_ID secret}"
: "${RUNNER_TEMP:?run this in a GitHub Actions step}" "${GITHUB_OUTPUT:?}"

keychain="$RUNNER_TEMP/rune-signing.keychain-db"
certificate="$RUNNER_TEMP/rune-signing.p12"
profile="archductor-notary"
# The keychain needs a password; nobody needs to know it after this step.
password="$(openssl rand -hex 24)"

trap 'rm -f "$certificate"' EXIT
base64 --decode <<<"$MACOS_CERT_P12_BASE64" >"$certificate"

security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 21600 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security import "$certificate" -P "$MACOS_CERT_PASSWORD" -f pkcs12 \
  -k "$keychain" -T /usr/bin/codesign -T /usr/bin/security >/dev/null
security set-key-partition-list -S apple-tool:,apple: -k "$password" "$keychain" >/dev/null
# In front of the keychains already searched, so codesign finds it.
existing=()
while IFS= read -r line; do
  line="${line#"${line%%[![:space:]]*}"}"
  line="${line%\"}"
  existing+=("${line#\"}")
done < <(security list-keychains -d user)
security list-keychains -d user -s "$keychain" "${existing[@]}"

identity="$(security find-identity -v -p codesigning "$keychain" |
  sed -n 's/.*"\(Developer ID Application: [^"]*\)".*/\1/p' | head -n 1)"
[[ -n "$identity" ]] || { echo "the certificate holds no Developer ID Application identity" >&2; exit 1; }

# In the login keychain: `rune bundle` passes the profile's name only, and
# notarytool looks for a named profile there.
xcrun notarytool store-credentials "$profile" --apple-id "$MACOS_APPLE_ID" \
  --team-id "$MACOS_APPLE_TEAM_ID" --password "$MACOS_APPLE_APP_SPECIFIC_PASSWORD" >/dev/null

# The log is public. The runner hides this value in every line from here on.
echo "::add-mask::$identity"
{
  echo "identity=$identity"
  echo "notary_profile=$profile"
} >>"$GITHUB_OUTPUT"
echo "ready to sign with a Developer ID certificate"
