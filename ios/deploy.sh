#!/usr/bin/env bash
# Installs the built app on the simulator or a device, optionally running it, or removes it.
# Usage: deploy.sh [--device] [--run | --remove]
# Pick the target with IOS_SIMULATOR or IOS_DEVICE (see env.sh).
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/env.sh"

PLATFORM=sim
ACTION=install
while [[ $# -gt 0 ]]; do
    case "$1" in
    --device) PLATFORM=device ;;
    --run) ACTION=run ;;
    --remove) ACTION=remove ;;
    *) die "unknown option '$1' (expected --device, --run or --remove)" ;;
    esac
    shift
done
select_platform "$PLATFORM"

[[ "$(uname -s)" == Darwin ]] || die "deploying to iOS needs macOS with Xcode"

if [[ "$PLATFORM" == sim ]]; then
    SIM="${IOS_SIMULATOR:-$(first_iphone_simulator)}"
    [[ -n "$SIM" ]] || die "no iPhone simulator found, create one in Xcode or set IOS_SIMULATOR"

    if [[ "$ACTION" == remove ]]; then
        echo "Removing $BUNDLE_ID from simulator $SIM"
        exec xcrun simctl uninstall "$SIM" "$BUNDLE_ID"
    fi

    [[ -d "$APP" ]] || die "no simulator build found, run ios/build.sh first"
    xcrun simctl boot "$SIM" 2>/dev/null || true # already booted
    xcrun simctl bootstatus "$SIM" -b >/dev/null
    open -a Simulator

    echo "Installing on simulator $SIM"
    xcrun simctl install "$SIM" "$APP"

    if [[ "$ACTION" == run ]]; then
        # Logs print in this terminal; Ctrl+C stops the app.
        exec env SIMCTL_CHILD_RUST_LOG="${RUST_LOG:-tasku_peatus=debug,warn}" \
            xcrun simctl launch --console-pty --terminate-running-process "$SIM" "$BUNDLE_ID"
    fi
else
    [[ -n "$IOS_DEVICE" ]] || die "set IOS_DEVICE (see: xcrun devicectl list devices)"

    if [[ "$ACTION" == remove ]]; then
        echo "Removing $BUNDLE_ID from $IOS_DEVICE"
        exec xcrun devicectl device uninstall app --device "$IOS_DEVICE" "$BUNDLE_ID"
    fi

    [[ -d "$APP" ]] || die "no device build found, run ios/build.sh --device first"

    echo "Installing on $IOS_DEVICE"
    xcrun devicectl device install app --device "$IOS_DEVICE" "$APP"

    if [[ "$ACTION" == run ]]; then
        exec xcrun devicectl device process launch --console --terminate-existing \
            --environment-variables "{\"RUST_LOG\": \"${RUST_LOG:-tasku_peatus=debug,warn}\"}" \
            --device "$IOS_DEVICE" "$BUNDLE_ID"
    fi
fi
