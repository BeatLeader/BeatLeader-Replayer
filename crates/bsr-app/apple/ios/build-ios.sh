#!/bin/sh
# (iOS 1) The iOS / iPadOS app (docs/Native.md 25): cargo builds bsr-app's own executable for the device or the
# simulator, and BeatLeaderReplays.xcodeproj packages it (Info.plist, the asset catalog, the entitlements) and signs it.
# Xcode never runs cargo: the binary's path goes in as the build setting BSR_APP_BINARY.
#   sh build-ios.sh sim <derived data dir>               the simulator's app (aarch64-apple-ios-sim), ad-hoc signed
#   sh build-ios.sh device <derived data dir> <team id>  a device's app (aarch64-apple-ios), Xcode's automatic signing
#                                                        (in Terminal: it may use the keychain and register the device)
# cargo uses CARGO_TARGET_DIR when it is set; BSR_APP_RELEASE names the build (the version label);
# BSR_REESABERS_FRAMEWORK names the ReeSabers module's ReeSabers.framework for this platform (ReeSabers-Rust
# tools/build.py --ios), embedded in the app's Frameworks and signed with it (unset: an app without ReeSabers). The last
# line is "OK: <the .app>" or "FAIL: <step>".
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../../../.." && pwd)
KIND="${1:-}"
DD="${2:-}"
TEAM="${3:-}"
case "$KIND" in
    sim) TRIPLE=aarch64-apple-ios-sim; SDK=iphonesimulator; DEST="generic/platform=iOS Simulator" ;;
    device) TRIPLE=aarch64-apple-ios; SDK=iphoneos; DEST="generic/platform=iOS" ;;
    *) echo "usage: sh build-ios.sh sim|device <derived data dir> [team id]"; echo "FAIL: usage"; exit 2 ;;
esac
if [ -z "$DD" ]; then echo "FAIL: no derived data dir"; exit 2; fi
if [ "$KIND" = device ] && [ -z "$TEAM" ]; then echo "FAIL: a device build needs the team id"; exit 2; fi
export IPHONEOS_DEPLOYMENT_TARGET=16.0
TARGET_DIR="${CARGO_TARGET_DIR:-$ROOT/target}"
echo "== cargo build --release --target $TRIPLE -p bsr-app ($(date -u +%H:%M:%SZ))"
(cd "$ROOT" && cargo build --release --locked --target "$TRIPLE" -p bsr-app) || { echo "FAIL: cargo"; exit 1; }
BIN="$TARGET_DIR/$TRIPLE/release/bsr-app"
ls -l "$BIN" || { echo "FAIL: no binary"; exit 1; }
echo "== xcodebuild $SDK ($(date -u +%H:%M:%SZ))"
FW="${BSR_REESABERS_FRAMEWORK:-}"
if [ "$KIND" = sim ]; then
    xcodebuild -project "$HERE/BeatLeaderReplays.xcodeproj" -scheme BeatLeaderReplays -configuration Release -sdk "$SDK" -destination "$DEST" -derivedDataPath "$DD" BSR_APP_BINARY="$BIN" BSR_REESABERS_FRAMEWORK="$FW" CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY=- DEVELOPMENT_TEAM= build || { echo "FAIL: xcodebuild"; exit 1; }
else
    xcodebuild -project "$HERE/BeatLeaderReplays.xcodeproj" -scheme BeatLeaderReplays -configuration Release -sdk "$SDK" -destination "$DEST" -derivedDataPath "$DD" -allowProvisioningUpdates BSR_APP_BINARY="$BIN" BSR_REESABERS_FRAMEWORK="$FW" CODE_SIGN_STYLE=Automatic DEVELOPMENT_TEAM="$TEAM" build || { echo "FAIL: xcodebuild"; exit 1; }
fi
case "$KIND" in
    sim) APP="$DD/Build/Products/Release-iphonesimulator/BeatLeaderReplays.app" ;;
    device) APP="$DD/Build/Products/Release-iphoneos/BeatLeaderReplays.app" ;;
esac
if [ -n "$FW" ]; then
    codesign --verify --strict -vv "$APP/Frameworks/ReeSabers.framework" || { echo "FAIL: the ReeSabers framework's signature"; exit 1; }
fi
codesign --verify --strict -vv "$APP" || { echo "FAIL: codesign --verify"; exit 1; }
echo "OK: $APP"
