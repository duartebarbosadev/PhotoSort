#!/usr/bin/env bash
# Send a file to Apple's notary service, wait for the answer and fail unless it is accepted.
# Reads APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD. Stapling is up to the caller.
set -euo pipefail

file="$1"
credentials=(--apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" --password "$APPLE_APP_PASSWORD")
result="$(mktemp)"
trap 'rm -f "$result"' EXIT
xcrun notarytool submit "$file" "${credentials[@]}" --wait --timeout 1h --output-format json > "$result" || true
cat "$result"
# A timed-out wait has no status, and a failed upload has no id either.
status="$(plutil -extract status raw "$result")" || status=unknown
if [[ "$status" != Accepted ]]; then
  if id="$(plutil -extract id raw "$result")"; then
    xcrun notarytool log "$id" "${credentials[@]}" || true
  fi
  echo "::error::Notarization of $file finished with status $status"
  exit 1
fi
