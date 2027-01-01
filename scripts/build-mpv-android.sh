#!/usr/bin/env bash
# Builds libmpv and what it needs for Android from pinned sources, as an LGPL build like the one of
# the Windows release. Nothing prebuilt goes into the APK, which F-Droid asks for.
#
#   scripts/build-mpv-android.sh [arm64-v8a] [x86_64]
#
# Needs: ANDROID_HOME with the NDK of scripts/android-ndk.sh (or ANDROID_NDK_HOME pointing at that
# version), git, meson, ninja, nasm, pkg-config, make, CMake, python3 with jinja2. Writes the libraries to
# vendor/android/<abi>/. Runs on Linux, and on Windows in an MSYS2 UCRT64 shell (docs/ANDROID.md).
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
WORK=${MPV_WORK:-$ROOT/target/mpv-android}
OUT=$ROOT/vendor/android
. "$ROOT/scripts/android-ndk.sh"
NDK=$ANDROID_NDK_HOME
# minSdk of android/app/build.gradle.
API=26
JOBS=${JOBS:-$(nproc)}
case $(uname -s) in
    # The programs of Windows don't know the folders of MSYS2, both understand E:/ paths.
    MINGW* | MSYS*)
        HOST_TAG=windows-x86_64
        ROOT=$(cygpath -m "$ROOT") WORK=$(cygpath -m "$WORK") OUT=$(cygpath -m "$OUT") NDK=$(cygpath -m "$NDK")
        ;;
    *) HOST_TAG=linux-x86_64 ;;
esac
SYSROOT=$NDK/toolchains/llvm/prebuilt/$HOST_TAG/sysroot
TOOLS=$NDK/toolchains/llvm/prebuilt/$HOST_TAG/bin
[ -x "$TOOLS/llvm-ar" ] || { echo "No NDK at $NDK" >&2; exit 1; }
# Without these two the libraries differ with the folder and the day they were built in.
export SOURCE_DATE_EPOCH=${SOURCE_DATE_EPOCH:-$(git -C "$ROOT" log -1 --format=%ct)}
MAP=(-ffile-prefix-map="$WORK"=/work -ffile-prefix-map="$NDK"=/ndk)

# name, repository, tag, commit. A tag that was moved stops the build.
SOURCES="
mbedtls   https://github.com/Mbed-TLS/mbedtls      v3.6.8         82e69999f91126589a28b70dd75b69fbcabe2711
dav1d     https://github.com/videolan/dav1d        1.5.5          6c7bee685677fd997a431302be4fea8ea4017606
ffmpeg    https://github.com/FFmpeg/FFmpeg         n8.1.4         b591b1fc0f69af869a2462963b96ef8aeeb456b6
freetype  https://github.com/freetype/freetype     VER-2-13-3     42608f77f20749dd6ddc9e0536788eaad70ea4b5
fribidi   https://github.com/fribidi/fribidi       v1.0.18        15393e4937aa95bcf865d92143735746aeb654fa
harfbuzz  https://github.com/harfbuzz/harfbuzz     15.2.0         ed51d202cfd0c29372d3ee056eb0dc715688a410
libass    https://github.com/libass/libass         0.17.5         4a05d8127f525943ebf45fdc6497c9e665947f0d
placebo   https://github.com/haasn/libplacebo      v7.387.0       275f7dea27924cdd34ab2e6c20e448b6bc4fab65
mpv       https://github.com/mpv-player/mpv        v0.42.0        b0841e8c4d156b8403dc1876c4cbd9011eb583f3
"

fetch() {
    local name=$1 repo=$2 tag=$3 commit=$4 dir=$WORK/src/$1
    if [ ! -d "$dir/.git" ]; then
        rm -rf "$dir"
        git -c advice.detachedHead=false -c core.autocrlf=false clone -q --depth 1 --branch "$tag" \
            --recurse-submodules --shallow-submodules "$repo" "$dir"
    fi
    local got
    got=$(git -C "$dir" rev-parse HEAD)
    if [ "$commit" != "-" ] && [ "$got" != "$commit" ]; then
        echo "$name: $tag is $got, expected $commit" >&2
        exit 1
    fi
    echo "$name $tag $got"
}

mkdir -p "$WORK/src"
while read -r name repo tag commit; do
    [ -n "$name" ] && fetch "$name" "$repo" "$tag" "$commit"
done <<<"$SOURCES"

build_abi() {
    local abi=$1 triple cpu family arch
    case $abi in
        arm64-v8a) triple=aarch64-linux-android cpu=armv8-a family=aarch64 arch=aarch64 ;;
        x86_64) triple=x86_64-linux-android cpu=x86-64 family=x86_64 arch=x86_64 ;;
        *) echo "Unknown ABI $abi" >&2; exit 1 ;;
    esac
    local prefix=$WORK/prefix/$abi build=$WORK/build/$abi
    # clang with the target is what the NDK's wrappers run, and needs no shell on Windows.
    local cc="$TOOLS/clang --target=$triple$API" cxx="$TOOLS/clang++ --target=$triple$API"
    # Android 15 devices with 16 KiB pages need this.
    local ldflags="-Wl,-z,max-page-size=16384"
    mkdir -p "$prefix/lib/pkgconfig" "$build"
    # Meson judges a folder by the rules of Android and takes no drive letter. Without it, a path
    # still means the same folder, as everything is built on the drive of the sources.
    local meson_prefix=$prefix
    [[ $meson_prefix != ?:* ]] || meson_prefix=${meson_prefix#??}
    export PKG_CONFIG_LIBDIR=$prefix/lib/pkgconfig PKG_CONFIG_PATH=

    cat >"$build/cross.ini" <<EOF
[built-in options]
buildtype = 'release'
default_library = 'static'
wrap_mode = 'nodownload'
prefix = '$meson_prefix'
libdir = 'lib'
c_args = ['${MAP[0]}', '${MAP[1]}']
cpp_args = ['${MAP[0]}', '${MAP[1]}']
c_link_args = ['$ldflags']
cpp_link_args = ['$ldflags']
[binaries]
c = ['$TOOLS/clang', '--target=$triple$API']
cpp = ['$TOOLS/clang++', '--target=$triple$API']
ar = '$TOOLS/llvm-ar'
nm = '$TOOLS/llvm-nm'
strip = '$TOOLS/llvm-strip'
pkg-config = 'pkg-config'
nasm = 'nasm'
[host_machine]
system = 'android'
cpu_family = '$family'
cpu = '$cpu'
endian = 'little'
EOF

    meson_lib() {
        local name=$1
        shift
        [ -f "$build/$name/build.ninja" ] ||
            meson setup "$build/$name" "$WORK/src/$name" --cross-file "$build/cross.ini" "$@"
        ninja -C "$build/$name" -j"$JOBS"
        ninja -C "$build/$name" install >/dev/null
    }

    echo "== $abi: mbedtls"
    if [ ! -f "$prefix/lib/libmbedtls.a" ]; then
        cmake -S "$WORK/src/mbedtls" -B "$build/mbedtls" -G Ninja \
            -DCMAKE_TOOLCHAIN_FILE="$NDK/build/cmake/android.toolchain.cmake" \
            -DANDROID_ABI="$abi" -DANDROID_PLATFORM=android-$API \
            -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX="$prefix" -DCMAKE_INSTALL_LIBDIR=lib \
            -DCMAKE_C_FLAGS="${MAP[*]}" \
            -DENABLE_PROGRAMS=OFF -DENABLE_TESTING=OFF
        cmake --build "$build/mbedtls" -j "$JOBS"
        cmake --install "$build/mbedtls" >/dev/null
    fi

    echo "== $abi: dav1d"
    meson_lib dav1d -Denable_tools=false -Denable_tests=false

    echo "== $abi: ffmpeg"
    if [ ! -f "$prefix/lib/libavcodec.so" ]; then
        mkdir -p "$build/ffmpeg"
        (
            cd "$build/ffmpeg"
            # No --enable-gpl. version3 is for mbedtls (Apache 2.0), which makes it LGPL 3.
            "$WORK/src/ffmpeg/configure" \
                --target-os=android --enable-cross-compile --arch="$arch" \
                --cc="$cc" --cxx="$cxx" --ar="$TOOLS/llvm-ar" --nm="$TOOLS/llvm-nm" \
                --ranlib="$TOOLS/llvm-ranlib" --strip="$TOOLS/llvm-strip" \
                --pkg-config=pkg-config --pkg-config-flags=--static \
                --prefix="$prefix" --extra-cflags="-I$prefix/include ${MAP[*]}" \
                --extra-ldflags="-L$prefix/lib $ldflags" \
                --enable-shared --disable-static --enable-version3 \
                --enable-jni --enable-mediacodec --enable-mbedtls --enable-libdav1d \
                --disable-vulkan --disable-programs --disable-doc --disable-devices \
                --disable-muxers --disable-encoders --enable-encoder=mjpeg,png \
                --enable-muxer=mov,matroska,mpegts
            # FFmpeg keeps its configure line in the library: without the folders of this machine.
            sed -i "/^#define \(FFMPEG_CONFIGURATION\|.*DATADIR\) /{s|$WORK|/work|g;s|$NDK|/ndk|g}" config.h
            make -j"$JOBS"
            make install >/dev/null
        )
    fi

    echo "== $abi: freetype"
    meson_lib freetype -Dharfbuzz=disabled -Dpng=disabled -Dbzip2=disabled -Dbrotli=disabled -Dzlib=internal
    echo "== $abi: fribidi"
    meson_lib fribidi -Ddocs=false -Dtests=false -Dbin=false
    echo "== $abi: harfbuzz"
    meson_lib harfbuzz -Dtests=disabled -Ddocs=disabled -Dutilities=disabled -Dfreetype=enabled \
        -Dglib=disabled -Dgobject=disabled -Dcairo=disabled -Dicu=disabled
    echo "== $abi: libass"
    # Fonts come from /system/fonts and from what the video brings, see the player crate.
    # Its x86 assembly doesn't build for Android; x86_64 is only the emulator.
    local asm=enabled
    [ "$abi" = x86_64 ] && asm=disabled
    meson_lib libass -Dfontconfig=disabled -Ddirectwrite=disabled -Dcoretext=disabled \
        -Drequire-system-font-provider=false -Dasm=$asm
    echo "== $abi: libplacebo"
    meson_lib placebo -Dvulkan=disabled -Ddemos=false -Dtests=false

    echo "== $abi: mpv"
    # libmpv is the one shared library of its own; LGPL, as for Windows.
    meson_lib mpv --default-library=shared -Dgpl=false -Dlibmpv=true -Dcplayer=false \
        -Dlua=disabled -Djavascript=disabled -Diconv=disabled -Dmanpage-build=disabled \
        -Dvulkan=disabled -Dgl=enabled -Degl-android=enabled -Daudiotrack=enabled \
        -Dopensles=disabled -Dc_link_args="$ldflags -lc++_static -lc++abi"

    rm -rf "${OUT:?}/$abi"
    mkdir -p "$OUT/$abi"
    local lib
    for lib in mpv avcodec avdevice avfilter avformat avutil swresample swscale; do
        cp -L "$prefix/lib/lib$lib.so" "$OUT/$abi/"
        "$TOOLS/llvm-strip" --strip-unneeded "$OUT/$abi/lib$lib.so"
    done
    # Which of them need the C++ runtime of the NDK.
    if "$TOOLS/llvm-readelf" -d "$OUT/$abi"/*.so | grep -q 'libc++_shared'; then
        cp "$SYSROOT/usr/lib/$triple/libc++_shared.so" "$OUT/$abi/"
    fi
    # Every library they need has to be one of these or part of Android: a missing one would only
    # show when the first video is played.
    local needed
    for needed in $("$TOOLS/llvm-readelf" -d "$OUT/$abi"/*.so | sed -n 's/.*(NEEDED).*\[\(.*\)\]/\1/p' | sort -u); do
        [ -f "$OUT/$abi/$needed" ] ||
            [ -f "$SYSROOT/usr/lib/$triple/$API/$needed" ] ||
            { echo "$abi: $needed is needed but neither packed nor part of Android" >&2; exit 1; }
    done
    ls -l "$OUT/$abi"
}

# Their licences go into the APK along with them, under assets/native-licenses/.
notices=$OUT/licenses/native-licenses
mkdir -p "$notices"
notice() {
    local name=$1
    shift
    local file
    for file in "$@"; do
        cp "$WORK/src/$name/$file" "$notices/$name-$(basename "$file").txt"
    done
}
notice mpv Copyright LICENSE.LGPL
notice ffmpeg LICENSE.md COPYING.LGPLv2.1 COPYING.LGPLv3 COPYING.GPLv3
notice mbedtls LICENSE
notice dav1d COPYING
notice freetype LICENSE.TXT docs/FTL.TXT
notice fribidi COPYING
notice harfbuzz COPYING
notice libass COPYING
notice placebo LICENSE

if [ $# -eq 0 ]; then
    set -- arm64-v8a x86_64
fi
for abi in "$@"; do
    build_abi "$abi"
done
