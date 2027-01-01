#!/usr/bin/env bash
# Sourced by the Android build scripts: the one NDK every build uses. A shell or CI runner may
# name another one in ANDROID_NDK_HOME, which would silently build something else than documented.
# The same version as in android/app/build.gradle and the F-Droid recipe.
NDK_VERSION=28.2.13676358

ndk=${ANDROID_HOME:-$HOME/Android/Sdk}/ndk/$NDK_VERSION
[ -d "$ndk" ] || ndk=${ANDROID_NDK_HOME:-$ndk}
if ! grep -qx "Pkg.Revision = $NDK_VERSION" "$ndk/source.properties" 2>/dev/null; then
    echo "NDK $NDK_VERSION is needed: not at $ndk (sdkmanager \"ndk;$NDK_VERSION\")" >&2
    exit 1
fi
export ANDROID_NDK_HOME=$ndk
unset ndk
