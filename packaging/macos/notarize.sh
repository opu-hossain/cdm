#!/usr/bin/env bash
# Notarize and staple a signed cdm .app, .zip, .dmg, or .pkg.
#
# Required environment:
#   APPLE_ID              Apple developer account
#   APPLE_TEAM_ID         Developer team identifier
#   APPLE_APP_PASSWORD    App-specific password (not the account password)
#
# Usage: notarize.sh dist/cdm-0.4.0-macos-universal.dmg
set -euo pipefail

ARTIFACT="${1:-}"
if [[ -z "$ARTIFACT" || ! -e "$ARTIFACT" ]]; then
  echo "usage: $0 <signed-artifact>" >&2
  exit 2
fi
for name in APPLE_ID APPLE_TEAM_ID APPLE_APP_PASSWORD; do
  if [[ -z "${!name:-}" ]]; then
    echo "$name must be set" >&2
    exit 2
  fi
done

xcrun notarytool submit "$ARTIFACT" \
  --apple-id "$APPLE_ID" \
  --team-id "$APPLE_TEAM_ID" \
  --password "$APPLE_APP_PASSWORD" \
  --wait
case "$ARTIFACT" in
  *.zip)
    # A zip cannot carry a stapled ticket; Gatekeeper fetches it online.
    ;;
  *)
    xcrun stapler staple "$ARTIFACT"
    xcrun stapler validate "$ARTIFACT"
    ;;
esac
