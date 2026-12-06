#!/bin/bash
# Собирает .app-бандл из уже собранного target/release/yamusic-rs: Info.plist, бинарник и
# значок. Без бандла macOS не знает ни имени приложения, ни его иконки, и в Dock оно
# выглядит как голый процесс терминала. Требует только системные sips и iconutil.
# Результат: target/macos/Яндекс Музыка RS.app.
set -euo pipefail
cd "$(dirname "$0")/.."

VERSION=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
APP_NAME="Яндекс Музыка RS"
BUNDLE_ID="ru.yamusic.rs"
EXECUTABLE="yamusic-rs"
OUT="target/macos"
APP="$OUT/$APP_NAME.app"
BIN="target/release/$EXECUTABLE"

if [ ! -x "$BIN" ]; then
  echo "Сначала соберите бинарник: cargo build --release" >&2
  exit 1
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
install -m755 "$BIN" "$APP/Contents/MacOS/$EXECUTABLE"

# Значок: iconutil хочет ровно эти имена и размеры. Исходник — 256.png из пакета,
# крупные размеры апскейлим (для иконки в Dock этого достаточно).
SRC="packaging/icons/256.png"
ICONSET="$(mktemp -d)/app.iconset"
mkdir -p "$ICONSET"
emit() { sips -z "$1" "$1" "$SRC" --out "$ICONSET/$2" >/dev/null 2>&1; }
emit 16 icon_16x16.png
emit 32 icon_16x16@2x.png
emit 32 icon_32x32.png
emit 64 icon_32x32@2x.png
emit 128 icon_128x128.png
emit 256 icon_128x128@2x.png
emit 256 icon_256x256.png
emit 512 icon_256x256@2x.png
emit 512 icon_512x512.png
emit 1024 icon_512x512@2x.png
if ! iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/app.icns" 2>/dev/null; then
  echo "предупреждение: значок собрать не удалось, бандл будет без иконки" >&2
fi
rm -rf "$(dirname "$ICONSET")"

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
    <string>11.0</string>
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

echo "готово: $APP"
echo "запуск: open \"$APP\""
