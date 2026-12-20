#!/bin/bash
# Build Indoor Ride, sign it with your own code-signing certificate, and run it (macOS).
#
# macOS remembers "Always Allow" for the keychain by the app's signature. A plain
# `cargo run` build has a new signature after every rebuild, so macOS asks again after each
# `git pull`. Signed with the same certificate every time, the app keeps its permission.
# Making the certificate (once) is in the README, under "Build and run".
set -euo pipefail

IDENTITY="Indoor Ride Developer"

cd "$(dirname "$0")/.."
cargo build --release
app=target/release/rustride

if grep -q "\"$IDENTITY\"" < <(security find-identity -p codesigning); then
    codesign --force --sign "$IDENTITY" --identifier org.indoor-ride.app "$app"
else
    echo "No code-signing certificate named \"$IDENTITY\": running unsigned, so macOS" >&2
    echo "asks for the keychain again after each rebuild. See the README to make one." >&2
fi

exec "$app" "$@"
