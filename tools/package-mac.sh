#!/bin/bash
# Build "Indoor Ride.app" (macOS): the release build in an app bundle with its icon and the
# text macOS shows when it asks for Bluetooth, signed like tools/run-mac.sh so the
# keychain's "Always Allow" carries over.
#
#   tools/package-mac.sh            builds target/release/Indoor Ride.app
#   tools/package-mac.sh --install  also copies it to /Applications
#
# Needs the Xcode Command Line Tools (sips, iconutil, codesign). Making the certificate
# (once) is in the README, under "Build and run".
set -euo pipefail

IDENTITY="Indoor Ride Developer"
BUNDLE_ID="org.indoor-ride.app"
NAME="Indoor Ride"

install=false
case "${1:-}" in
    "") ;;
    --install) install=true ;;
    *)
        echo "Usage: $0 [--install]" >&2
        exit 2
        ;;
esac

cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
cargo build --release

app="target/release/$NAME.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/rustride "$app/Contents/MacOS/rustride"

# The icon: every size macOS wants, from the 512 px PNG (1024 px for 512@2x is upscaled).
iconset=$(mktemp -d)/AppIcon.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" assets/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil --convert icns "$iconset" --output "$app/Contents/Resources/AppIcon.icns"
rm -rf "$(dirname "$iconset")"

cat >"$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleDisplayName</key>
    <string>$NAME</string>
    <key>CFBundleExecutable</key>
    <string>rustride</string>
    <key>CFBundleIconFile</key>
    <string>AppIcon</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>$NAME</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$version</string>
    <key>CFBundleVersion</key>
    <string>$version</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.healthcare-fitness</string>
    <key>LSMinimumSystemVersion</key>
    <string>11.0</string>
    <key>NSBluetoothAlwaysUsageDescription</key>
    <string>Indoor Ride uses Bluetooth to control your smart trainer and to read your heart-rate strap and BikeControl's buttons.</string>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSHumanReadableCopyright</key>
    <string>MIT License. Based on RustRide by Providence IT.</string>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

if grep -q "\"$IDENTITY\"" < <(security find-identity -p codesigning); then
    codesign --force --sign "$IDENTITY" --identifier "$BUNDLE_ID" "$app"
else
    # Ad hoc, so macOS runs it on this Mac; the keychain asks again after each build.
    codesign --force --sign - --identifier "$BUNDLE_ID" "$app"
    echo "No code-signing certificate named \"$IDENTITY\": signed ad hoc, so macOS asks" >&2
    echo "for the keychain again after each build. See the README to make one." >&2
fi
codesign --verify --strict "$app"
echo "Built $app ($version)"

if $install; then
    rm -rf "/Applications/$NAME.app"
    ditto "$app" "/Applications/$NAME.app"
    echo "Installed /Applications/$NAME.app"
fi
