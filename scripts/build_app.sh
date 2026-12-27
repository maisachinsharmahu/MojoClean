#!/bin/bash
# Builds dist/MojoClean.app, for this Mac or for the target given:
#   build_app.sh [aarch64-apple-darwin|x86_64-apple-darwin]
set -euo pipefail
cd "$(dirname "$0")/.."
# The program must not carry the folder names of whoever built it.
s=$'\x1f'
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/home${s}--remap-path-prefix=$PWD=/mojoclean"
if [ -n "${1:-}" ]; then
  rustup target add "$1" >/dev/null 2>&1
  cargo build --release --target "$1"
  bin=target/$1/release/MojoClean
else
  cargo build --release
  bin=target/release/MojoClean
fi
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=dist/MojoClean.app
rm -rf "$app" dist/icon.iconset
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" dist/icon.iconset
cp "$bin" "$app/Contents/MacOS/"
for s in 16 32 128 256 512; do
  sips -z $s $s Resources/icon.png --out "dist/icon.iconset/icon_${s}x${s}.png" >/dev/null
  sips -z $((s * 2)) $((s * 2)) Resources/icon.png --out "dist/icon.iconset/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns dist/icon.iconset -o "$app/Contents/Resources/AppIcon.icns"
rm -rf dist/icon.iconset
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>MojoClean</string>
<key>CFBundleIdentifier</key><string>com.mojoclean.app</string>
<key>CFBundleName</key><string>MojoClean</string>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHumanReadableCopyright</key><string>© 2026 Sachin Sharma, sachinsharma.dev. Apache License 2.0</string>
<key>LSUIElement</key><true/>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
codesign --force --sign - "$app"
echo "$app $version"
