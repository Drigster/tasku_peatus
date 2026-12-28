# Shared settings for the iOS scripts. Sourced, not executed.
# Every value can be overridden from the environment. Written for the bash 3.2
# that ships with macOS.

PROJECT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
IOS_DIR="$PROJECT_DIR/ios"
BUNDLE_ID=dev.drigster.taskupeatus
APP_NAME=TaskuPeatus

# Must match MinimumOSVersion in Info.plist. rustc and the cc crate read it.
export IPHONEOS_DEPLOYMENT_TARGET="${IPHONEOS_DEPLOYMENT_TARGET:-17.0}"

# Simulator to use, by name or UDID. Empty means the first available iPhone.
IOS_SIMULATOR="${IOS_SIMULATOR:-}"
# Physical device to use, by name, UDID or ECID (see `xcrun devicectl list devices`).
IOS_DEVICE="${IOS_DEVICE:-}"
# Signing for device builds: an identity from `security find-identity -v -p codesigning`
# and a provisioning profile whose App ID matches BUNDLE_ID.
IOS_SIGN_IDENTITY="${IOS_SIGN_IDENTITY:-}"
IOS_PROVISIONING_PROFILE="${IOS_PROVISIONING_PROFILE:-}"

die() {
    echo "error: $*" >&2
    exit 1
}

# Sets RUST_TARGET and APP for a simulator ("sim") or device ("device") build.
select_platform() {
    case "$1" in
    sim) RUST_TARGET=aarch64-apple-ios-sim ;;
    device) RUST_TARGET=aarch64-apple-ios ;;
    *) die "unknown platform '$1'" ;;
    esac
    APP="$PROJECT_DIR/target/ios/$1/$APP_NAME.app"
}

# Prints the UDID of the first available iPhone simulator.
first_iphone_simulator() {
    xcrun simctl list devices available |
        grep -m1 -E '^ +iPhone' |
        grep -oE '[0-9A-F]{8}(-[0-9A-F]{4}){3}-[0-9A-F]{12}'
}
