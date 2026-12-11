#!/bin/sh
# (Native 14) The x86_64 AppImage of bsr-app (docs/Native.md 22): an AppDir with AppRun, the program (stripped copy),
# the .desktop file, the icon (web/assets/img: 196 px at the root and .DirIcon, 128 px in hicolor), the .bsor MIME type
# and the third-party notices, packed by appimagetool with a given (pinned) type2 runtime. Builds into a new folder;
# removes nothing.
# usage: sh build-appimage.sh <bsr-app binary> <new out dir> <appimagetool AppImage> <runtime file> <notices .txt>
#        [<file version, default 0.1.0-test2>] [<ReeSabers module libreesabers.so>]
# The AppImage: <out dir>/Beat-Saber-Replayer-<file version>-linux-x86_64.AppImage. appimagetool runs with
# --appimage-extract-and-run (no FUSE needed for the tool); set TMPDIR to keep its extraction where you want it.
# The ReeSabers module goes beside the program (usr/bin/libreesabers.so), where the app looks for it.
set -eu
HERE="$(cd "$(dirname "$0")" && pwd)"
REPO="$(cd "$HERE/../../.." && pwd)"
BIN="$1"
OUT="$2"
TOOL="$3"
RUNTIME="$4"
NOTICES="$5"
VER="${6:-0.1.0-test2}"
MODULE="${7:-}"
if [ -e "$OUT" ]; then
  echo "build-appimage: $OUT exists: give a new folder" >&2
  exit 2
fi
APPDIR="$OUT/Beat-Saber-Replayer.AppDir"
NAME="Beat-Saber-Replayer-$VER-linux-x86_64.AppImage"
mkdir -p "$APPDIR/usr/bin" "$APPDIR/usr/share/applications" "$APPDIR/usr/share/mime/packages" "$APPDIR/usr/share/icons/hicolor/128x128/apps" "$APPDIR/usr/share/doc/beat-saber-replayer"
cp "$BIN" "$APPDIR/usr/bin/beat-saber-replayer"
strip --strip-all "$APPDIR/usr/bin/beat-saber-replayer"
cp "$HERE/AppRun" "$APPDIR/AppRun"
chmod 755 "$APPDIR/AppRun" "$APPDIR/usr/bin/beat-saber-replayer"
if [ -n "$MODULE" ]; then
  cp "$MODULE" "$APPDIR/usr/bin/libreesabers.so"
  chmod 755 "$APPDIR/usr/bin/libreesabers.so"
fi
cp "$HERE/com.beatleader.replay.desktop" "$APPDIR/com.beatleader.replay.desktop"
cp "$HERE/com.beatleader.replay.desktop" "$APPDIR/usr/share/applications/com.beatleader.replay.desktop"
cp "$HERE/com.beatleader.replay.xml" "$APPDIR/usr/share/mime/packages/com.beatleader.replay.xml"
cp "$REPO/web/assets/img/favicon-196x196.png" "$APPDIR/com.beatleader.replay.png"
cp "$REPO/web/assets/img/favicon-196x196.png" "$APPDIR/.DirIcon"
cp "$REPO/web/assets/img/favicon-128.png" "$APPDIR/usr/share/icons/hicolor/128x128/apps/com.beatleader.replay.png"
cp "$NOTICES" "$APPDIR/usr/share/doc/beat-saber-replayer/THIRD-PARTY-NOTICES.txt"
find "$APPDIR" -type f -exec ls -l {} +
ARCH=x86_64 VERSION="$VER" "$TOOL" --appimage-extract-and-run --runtime-file "$RUNTIME" "$APPDIR" "$OUT/$NAME"
chmod 755 "$OUT/$NAME"
ls -l "$OUT/$NAME"
sha256sum "$OUT/$NAME"
