#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

SKIP_BUILD=0
if [[ "${1:-}" == "--skip-build" ]]; then
  SKIP_BUILD=1
fi

VERSION="$(python3 -c 'import json, subprocess; m = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1"])); print(next(p["version"] for p in m["packages"] if p["name"] == "unreal-hub"))')"

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  cargo build --release --locked
fi

APP_BIN="target/release/unreal-hub"
DIST="target/dist"
APP_BUNDLE="target/macos/UnrealHub.app"
ICONSET="target/icon.iconset"
DMG_ROOT="target/dmg-root"

rm -rf "$DIST" target/macos "$ICONSET" "$DMG_ROOT" target/AppIcon.icns
mkdir -p "$DIST" "$APP_BUNDLE/Contents/MacOS" "$APP_BUNDLE/Contents/Resources" "$ICONSET" "$DMG_ROOT"

# --- AppIcon.icns ---
sips -z 16 16     -s format png assets/icon.png --out "$ICONSET/icon_16x16.png" >/dev/null
sips -z 32 32     -s format png assets/icon.png --out "$ICONSET/icon_16x16@2x.png" >/dev/null
sips -z 32 32     -s format png assets/icon.png --out "$ICONSET/icon_32x32.png" >/dev/null
sips -z 64 64     -s format png assets/icon.png --out "$ICONSET/icon_32x32@2x.png" >/dev/null
sips -z 128 128   -s format png assets/icon.png --out "$ICONSET/icon_128x128.png" >/dev/null
sips -z 256 256   -s format png assets/icon.png --out "$ICONSET/icon_128x128@2x.png" >/dev/null
sips -z 256 256   -s format png assets/icon.png --out "$ICONSET/icon_256x256.png" >/dev/null
sips -z 512 512   -s format png assets/icon.png --out "$ICONSET/icon_256x256@2x.png" >/dev/null
sips -z 512 512   -s format png assets/icon.png --out "$ICONSET/icon_512x512.png" >/dev/null
sips -z 1024 1024 -s format png assets/icon.png --out "$ICONSET/icon_512x512@2x.png" >/dev/null
iconutil -c icns "$ICONSET" -o target/AppIcon.icns

# --- .app bundle ---
cp "$APP_BIN" "$APP_BUNDLE/Contents/MacOS/unreal-hub"
chmod 0755 "$APP_BUNDLE/Contents/MacOS/unreal-hub"
cp target/AppIcon.icns "$APP_BUNDLE/Contents/Resources/AppIcon.icns"
cp LICENSE "$APP_BUNDLE/Contents/Resources/LICENSE.txt"

cat > "$APP_BUNDLE/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleDevelopmentRegion</key>
  <string>en</string>
  <key>CFBundleExecutable</key>
  <string>unreal-hub</string>
  <key>CFBundleIconFile</key>
  <string>AppIcon</string>
  <key>CFBundleIdentifier</key>
  <string>com.unrealhub.manager</string>
  <key>CFBundleInfoDictionaryVersion</key>
  <string>6.0</string>
  <key>CFBundleName</key>
  <string>UnrealHub</string>
  <key>CFBundleDisplayName</key>
  <string>UnrealHub</string>
  <key>CFBundlePackageType</key>
  <string>APPL</string>
  <key>CFBundleShortVersionString</key>
  <string>${VERSION}</string>
  <key>CFBundleVersion</key>
  <string>${VERSION}</string>
  <key>LSMinimumSystemVersion</key>
  <string>11.0</string>
  <key>NSHighResolutionCapable</key>
  <true/>
</dict>
</plist>
EOF

codesign --force --deep --sign - "$APP_BUNDLE"

# --- .zip & .dmg ---
ZIP_NAME="UnrealHub-${VERSION}-arm64-mac.zip"
ZIP_FILE="$DIST/$ZIP_NAME"
ditto -c -k --sequesterRsrc --keepParent "$APP_BUNDLE" "$ZIP_FILE"

DMG_NAME="UnrealHub-${VERSION}-arm64.dmg"
DMG_FILE="$DIST/$DMG_NAME"
cp -R "$APP_BUNDLE" "$DMG_ROOT/UnrealHub.app"
ln -s /Applications "$DMG_ROOT/Applications"
hdiutil create -volname "UnrealHub" -srcfolder "$DMG_ROOT" -ov -format UDZO "$DMG_FILE"

# --- latest-mac.yml ---
python3 - "$VERSION" "$ZIP_NAME" "$ZIP_FILE" "$DMG_NAME" "$DMG_FILE" "$DIST/latest-mac.yml" <<'PY'
import base64, datetime, hashlib, sys

version, zip_name, zip_path, dmg_name, dmg_path, out = sys.argv[1:7]

def info(path):
    data = open(path, "rb").read()
    return base64.b64encode(hashlib.sha512(data).digest()).decode("ascii"), len(data)

zip_sha, zip_size = info(zip_path)
dmg_sha, dmg_size = info(dmg_path)
date = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%S.%f")[:-3] + "Z"

with open(out, "w", encoding="utf-8", newline="\n") as f:
    f.write(
        f"version: {version}\n"
        f"files:\n"
        f"  - url: {zip_name}\n"
        f"    sha512: {zip_sha}\n"
        f"    size: {zip_size}\n"
        f"  - url: {dmg_name}\n"
        f"    sha512: {dmg_sha}\n"
        f"    size: {dmg_size}\n"
        f"path: {zip_name}\n"
        f"sha512: {zip_sha}\n"
        f"releaseDate: '{date}'\n"
    )
PY

ls -lh "$DIST"
