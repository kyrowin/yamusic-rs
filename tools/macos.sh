#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
APP_NAME="Яндекс Музыка RS"
BUNDLE_ID="ru.yamusic.rs"
EXECUTABLE="yamusic-rs"
OUT="target/macos"
APP="$OUT/$APP_NAME.app"
BIN="${2:-${CARGO_TARGET_DIR:-target}/release/$EXECUTABLE}"

if [ "$#" -gt 2 ] || { [ "$#" -ge 1 ] && [ "$1" != "--dmg" ]; }; then
  echo "Использование: $0 [--dmg [путь к бинарнику]]" >&2
  exit 2
fi

if [ ! -x "$BIN" ]; then
  echo "Сначала соберите бинарник: cargo build --locked --release" >&2
  exit 1
fi

ARCH=$(lipo -archs "$BIN")
case "$ARCH" in
  arm64|x86_64) ;;
  *) echo "Неподдерживаемая архитектура: $ARCH" >&2; exit 1 ;;
esac
MIN_OS=$(otool -l "$BIN" | awk '
  $1 == "cmd" { legacy = ($2 == "LC_VERSION_MIN_MACOSX") }
  $1 == "minos" || (legacy && $1 == "version") { version = $2 }
  END { if (version == "") exit 1; print version }
')

WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m755 "$BIN" "$APP/Contents/MacOS/$EXECUTABLE"

sips -s format icns packaging/icons/256.png --out "$APP/Contents/Resources/app.icns" >/dev/null
install -m 644 LICENSE "$APP/Contents/Resources/LICENSE"

cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key>
    <string>$APP_NAME</string>
    <key>CFBundleDisplayName</key>
    <string>$APP_NAME</string>
    <key>CFBundleIdentifier</key>
    <string>$BUNDLE_ID</string>
    <key>CFBundleExecutable</key>
    <string>$EXECUTABLE</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>$VERSION</string>
    <key>CFBundleVersion</key>
    <string>$VERSION</string>
    <key>CFBundleIconFile</key>
    <string>app.icns</string>
    <key>LSMinimumSystemVersion</key>
    <string>$MIN_OS</string>
    <key>LSApplicationCategoryType</key>
    <string>public.app-category.music</string>
    <key>NSQuitAlwaysKeepsWindows</key>
    <false/>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key>
    <true/>
    <key>NSPrincipalClass</key>
    <string>NSApplication</string>
</dict>
</plist>
PLIST

plutil -lint "$APP/Contents/Info.plist"
codesign --force --sign - "$APP"
codesign --verify --strict "$APP"

echo "готово: $APP"
echo "запуск: open \"$APP\""

if [ "${1:-}" = "--dmg" ]; then
  mkdir "$WORK/staging"
  ditto "$APP" "$WORK/staging/$APP_NAME.app"
  ln -s /Applications "$WORK/staging/Applications"

  DMG="yamusic-rs-macos-$ARCH.dmg"
  hdiutil create -volname "$APP_NAME" -srcfolder "$WORK/staging" \
    -format UDZO "$WORK/$DMG"
  hdiutil verify "$WORK/$DMG"
  mv -f "$WORK/$DMG" "$OUT/$DMG"
  (cd "$OUT" && shasum -a 256 "$DMG" > "$DMG.sha256")
  echo "образ: $OUT/$DMG"
fi
