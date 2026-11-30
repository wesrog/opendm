#!/bin/sh
# Build a release OpenDM.app into target/. No Tauri CLI needed.
set -eu
cd "$(dirname "$0")/.."

cargo build --release -p opendm-app --features custom-protocol
version=$(cargo metadata --no-deps --format-version 1 | sed -n 's/.*"name":"opendm-app","version":"\([^"]*\)".*/\1/p')

app=target/OpenDM.app
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/opendm-app "$app/Contents/MacOS/OpenDM"

iconset=$(mktemp -d)/OpenDM.iconset
mkdir -p "$iconset"
for size in 16 32 128 256; do
    sips -z $size $size app/icons/icon.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) app/icons/icon.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/OpenDM.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>OpenDM</string>
    <key>CFBundleDisplayName</key><string>OpenDM</string>
    <key>CFBundleIdentifier</key><string>org.opendm.app</string>
    <key>CFBundleExecutable</key><string>OpenDM</string>
    <key>CFBundleIconFile</key><string>OpenDM</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>${version}</string>
    <key>CFBundleVersion</key><string>${version}</string>
    <key>LSMinimumSystemVersion</key><string>12.0</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature: enough to run locally, not to distribute.
codesign --force --sign - "$app" 2>/dev/null
echo "Built $app (version ${version})"
