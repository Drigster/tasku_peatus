#!/usr/bin/env bash
# Builds tasku_peatus for iOS and assembles a signed .app bundle in target/ios.
# Usage: build.sh [--release] [--device] [extra cargo args...]
#   --device  build for a physical iPhone instead of the simulator. Needs
#             IOS_SIGN_IDENTITY and IOS_PROVISIONING_PROFILE (see env.sh).
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/env.sh"

PROFILE=debug
PLATFORM=sim
while [[ $# -gt 0 ]]; do
    case "$1" in
    --release) PROFILE=release ;;
    --device) PLATFORM=device ;;
    *) break ;;
    esac
    shift
done
select_platform "$PLATFORM"

[[ "$(uname -s)" == Darwin ]] || die "iOS builds need macOS with Xcode"
xcrun --sdk iphoneos --show-sdk-path >/dev/null 2>&1 ||
    die "iOS SDK not found, install Xcode and run: sudo xcode-select -s /Applications/Xcode.app/Contents/Developer"
if [[ "$PLATFORM" == device ]]; then
    [[ -n "$IOS_SIGN_IDENTITY" ]] || die "set IOS_SIGN_IDENTITY for device builds"
    [[ -f "$IOS_PROVISIONING_PROFILE" ]] || die "set IOS_PROVISIONING_PROFILE to a .mobileprovision file"
fi

cd "$PROJECT_DIR"
if [[ "$PROFILE" == release ]]; then
    cargo build --bin tasku_peatus --target "$RUST_TARGET" --release "$@"
else
    cargo build --bin tasku_peatus --target "$RUST_TARGET" "$@"
fi

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"

rm -rf "$APP"
mkdir -p "$APP"
cp "target/$RUST_TARGET/$PROFILE/tasku_peatus" "$APP/"
cp "$IOS_DIR/Info.plist" "$APP/"
plutil -replace CFBundleShortVersionString -string "$VERSION" "$APP/Info.plist"
plutil -replace CFBundleVersion -string "$VERSION" "$APP/Info.plist"

if [[ "$PLATFORM" == sim ]]; then
    # The simulator accepts an ad-hoc signature.
    codesign --force --sign - "$APP"
else
    # Sign with the entitlements the provisioning profile grants.
    WORK="$(mktemp -d)"
    trap 'rm -rf "$WORK"' EXIT
    security cms -D -i "$IOS_PROVISIONING_PROFILE" >"$WORK/profile.plist"
    /usr/libexec/PlistBuddy -x -c 'Print :Entitlements' "$WORK/profile.plist" >"$WORK/entitlements.plist"
    cp "$IOS_PROVISIONING_PROFILE" "$APP/embedded.mobileprovision"
    codesign --force --sign "$IOS_SIGN_IDENTITY" --entitlements "$WORK/entitlements.plist" "$APP"
fi

echo "Built $APP ($(du -sh "$APP" | cut -f1), $PROFILE, $PLATFORM)"
