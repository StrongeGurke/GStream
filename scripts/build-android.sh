#!/usr/bin/env bash
# Builds the APK of GStream for Android: cargo-ndk for the Rust library, Gradle for the package.
#
#   scripts/build-android.sh [debug|release] [arm64-v8a] [x86_64]
#
# Needs the Android SDK and NDK (ANDROID_HOME), cargo-ndk 4, Gradle 8.14 and libmpv from
# scripts/build-mpv-android.sh. A release APK is unsigned unless the GSTREAM_KEYSTORE variables
# name a key, see docs/ANDROID.md.
set -euo pipefail

cd "$(dirname "$0")/.."
export ANDROID_HOME=${ANDROID_HOME:-$HOME/Android/Sdk}
export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$ANDROID_HOME/ndk/28.2.13676358}

kind=${1:-debug}
[ $# -gt 0 ] && shift
[ $# -gt 0 ] || set -- arm64-v8a
case $kind in
    # Without debug info: it would make the library many times larger.
    debug) profile=() task=assembleDebug; export CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_STRIP=true ;;
    release) profile=(--release) task=assembleRelease ;;
    *) echo "debug or release, not $kind" >&2; exit 1 ;;
esac

targets=()
for abi in "$@"; do
    [ -f "vendor/android/$abi/libmpv.so" ] || {
        echo "vendor/android/$abi/libmpv.so is missing: scripts/build-mpv-android.sh $abi" >&2
        exit 1
    }
    targets+=(-t "$abi")
done

# Only what this build is asked for goes into the APK.
rm -rf android/app/src/main/jniLibs
# 16 KiB pages, as Android 15 devices may have them.
export RUSTFLAGS="${RUSTFLAGS:-} -C link-arg=-Wl,-z,max-page-size=16384"
# Keeps the paths of this machine out of the library, as reproducible builds need.
export RUSTFLAGS="$RUSTFLAGS --remap-path-prefix=$PWD=/gstream --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
cargo ndk "${targets[@]}" -P 26 -o android/app/src/main/jniLibs \
    rustc -p gstream --lib --crate-type cdylib --locked "${profile[@]}"

# APKs hold the ABIs that were built, not all that lie in vendor/.
filters=$(IFS=,; echo "$*")
gradle --no-daemon -p android ":app:$task" -Pabis="$filters"
ls -l android/app/build/outputs/apk/"$kind"/*.apk
