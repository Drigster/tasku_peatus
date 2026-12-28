#!/usr/bin/env bash
# Builds the Android APK (Rust library included) and copies it to target/android.
# Usage: build.sh [--release] [--no-self-update]
#   --release         release packaging instead of debug
#   --no-self-update  the flavor that neither checks for nor installs updates,
#                     instead of the one that installs them from GitHub
set -euo pipefail
source "$(dirname "${BASH_SOURCE[0]}")/env.sh"

VARIANT=debug
FLAVOR=github
for arg in "$@"; do
    case "$arg" in
    --release) VARIANT=release ;;
    --no-self-update) FLAVOR=noSelfUpdate ;;
    *) die "unknown option '$arg' (expected --release or --no-self-update)" ;;
    esac
done

[[ -d "$ANDROID_HOME" ]] || die "Android SDK not found at $ANDROID_HOME (set ANDROID_HOME)"
[[ -d "$ANDROID_NDK_HOME" ]] || die "Android NDK not found (set ANDROID_NDK_HOME)"
command -v cargo-ndk >/dev/null || die "cargo-ndk is required (cargo install cargo-ndk)"

# The Gradle preBuild step runs cargo-ndk, which always builds the Rust
# library in release mode for arm64-v8a.
(cd "$GRADLE_DIR" && ./gradlew "assemble${FLAVOR^}${VARIANT^}")

mkdir -p "$(dirname "$APK")"
cp "$GRADLE_DIR/app/build/outputs/apk/$FLAVOR/$VARIANT/app-$FLAVOR-$VARIANT.apk" "$APK"
echo "Built $APK ($(du -h "$APK" | cut -f1), $FLAVOR $VARIANT)"
