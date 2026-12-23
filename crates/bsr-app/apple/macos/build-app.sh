#!/bin/sh
# The macOS bundle "Beat Saber Replayer.app" from a bsr-app binary (the aarch64 and x86_64 release builds lipo'd into
# one, built with MACOSX_DEPLOYMENT_TARGET=11.0): this folder's Info.plist, AppIcon.icns from
# web/assets/img/favicon-196x196.png (sips + iconutil, 16 to 256 px) and an ad-hoc signature with the hardened runtime
# (the executable, then the bundle). Builds into a new folder; removes nothing.
# usage: sh build-app.sh <bsr-app binary> <new out dir>
# The last line is "OK: <the .app>".
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../../../.." && pwd)"
BIN="$1"
OUT="$2"
MODULE="${3:-}"
if [ -e "$OUT" ]; then
  echo "build-app: $OUT exists: give a new folder" >&2
  exit 2
fi
APP="$OUT/Beat Saber Replayer.app"
EXE="$APP/Contents/MacOS/Beat Saber Replayer"
LIB="$APP/Contents/Frameworks/libreesabers.dylib"
ICONS="$OUT/AppIcon.iconset"
SRC="$REPO/web/assets/img/favicon-196x196.png"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources" "$ICONS"
cp "$BIN" "$EXE"
chmod 755 "$EXE"
cp "$HERE/Info.plist" "$APP/Contents/Info.plist"
plutil -lint "$APP/Contents/Info.plist"
for SPEC in 16:icon_16x16 32:icon_16x16@2x 32:icon_32x32 64:icon_32x32@2x 128:icon_128x128 256:icon_128x128@2x 256:icon_256x256; do
  SIZE="${SPEC%%:*}"
  sips -z "$SIZE" "$SIZE" "$SRC" --out "$ICONS/${SPEC#*:}.png" | tail -n 1
done
iconutil -c icns "$ICONS" -o "$APP/Contents/Resources/AppIcon.icns"
if [ -n "$MODULE" ]; then
  mkdir -p "$APP/Contents/Frameworks"
  cp "$MODULE" "$LIB"
  chmod 755 "$LIB"
  codesign --force --timestamp=none --sign - "$LIB"
fi
codesign --force --timestamp=none --sign - "$EXE"
codesign --force --timestamp=none --sign - "$APP"
codesign --verify --strict --deep -v "$APP"
lipo -info "$EXE"
if [ -n "$MODULE" ]; then
  lipo -info "$LIB"
fi
echo "OK: $APP"
