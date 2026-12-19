#!/usr/bin/env bash
# Usage: packaging/macos/build-libmpv.sh PREFIX
#
# Builds libmpv for the architecture of this Mac into PREFIX/lib/libmpv.2.dylib, with FFmpeg,
# OpenSSL, libplacebo, libass and their dependencies linked in statically, for
# MACOSX_DEPLOYMENT_TARGET, and the licenses of every component into PREFIX/share/licenses.
# Every source below is pinned by version, URL and SHA-256. Each step leaves a stamp in
# PREFIX/stamps that covers its sources, its flags and every step before it, so a cached
# PREFIX only rebuilds what changed. Needs the Xcode tools, meson, ninja, nasm and pkgconf.
set -euo pipefail

prefix=$1
: "${MACOSX_DEPLOYMENT_TARGET:?MACOSX_DEPLOYMENT_TARGET must be set}"

mkdir -p "$prefix/stamps"
prefix=$(cd "$prefix" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
jobs=$(sysctl -n hw.ncpu)

# Only what this script builds is visible to pkg-config, never Homebrew.
export PKG_CONFIG_LIBDIR=$prefix/lib/pkgconfig
unset PKG_CONFIG_PATH

# shellcheck source=packaging/libmpv/common.sh
source "$(dirname "$0")/../libmpv/common.sh"

# Secure Transport, the TLS of macOS that FFmpeg can use, stops at TLS 1.2.
build_openssl() {
    fetch openssl https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz \
        809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
    (
        cd "$work/openssl"
        # Without SSL_CERT_FILE or SSL_CERT_DIR, certificates are looked up in /etc/ssl/cert.pem, which macOS keeps.
        ./Configure "darwin64-$(uname -m)-cc" --prefix="$prefix" --libdir=lib --openssldir=/etc/ssl \
            no-shared no-module no-dso no-engine no-legacy no-autoload-config no-tests no-docs no-apps
        make -j"$jobs"
        make install_sw
        collect_license openssl 3.5.10 Apache-2.0 https://www.openssl.org "$work/openssl" LICENSE.txt
    )
}

build_ffmpeg() {
    fetch ffmpeg https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz \
        1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
    (
        cd "$work/ffmpeg"
        ./configure --prefix="$prefix" --cc=clang --pkg-config-flags=--static \
            --enable-static --disable-shared --enable-pic --disable-debug \
            --disable-autodetect --disable-programs --disable-doc --disable-avdevice \
            --disable-encoders --disable-muxers \
            --enable-pthreads --enable-zlib --enable-bzlib --enable-iconv \
            --enable-openssl --enable-videotoolbox --enable-audiotoolbox \
            --enable-libdav1d
        have config.h '#define CONFIG_OPENSSL 1' '#define CONFIG_SECURETRANSPORT 0' \
            '#define CONFIG_VIDEOTOOLBOX 1' '#define CONFIG_AUDIOTOOLBOX 1' '#define CONFIG_LIBDAV1D 1' \
            '#define CONFIG_ZLIB 1' '#define FFMPEG_LICENSE "LGPL version 2.1 or later"'
        have config_components.h '#define CONFIG_TLS_PROTOCOL 1' '#define CONFIG_HTTPS_PROTOCOL 1' \
            '#define CONFIG_HLS_DEMUXER 1' '#define CONFIG_H264_VIDEOTOOLBOX_HWACCEL 1' \
            '#define CONFIG_HEVC_VIDEOTOOLBOX_HWACCEL 1' '#define CONFIG_LIBDAV1D_DECODER 1'
        make -j"$jobs"
        make install
        collect_license ffmpeg 9.1 LGPL-2.1-or-later https://ffmpeg.org "$work/ffmpeg" COPYING.LGPLv2.1 LICENSE.md
    )
}

build_libass() {
    fetch libass https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz \
        2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc
    meson_build "$work/libass" -Dcoretext=enabled -Dfontconfig=disabled -Ddirectwrite=disabled \
        -Dasm=enabled -Dlibunibreak=disabled -Dtest=disabled
    have "$work/libass/build/config.h" '#define CONFIG_CORETEXT 1'
    collect_license libass 0.17.5 ISC https://github.com/libass/libass "$work/libass" COPYING
}

build_mpv() {
    fetch mpv https://github.com/mpv-player/mpv/archive/refs/tags/v0.42.0.tar.gz \
        bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd
    # MetalLayer only exists in builds with Vulkan; its base class holds what this file reads.
    local view=$work/mpv/video/out/mac/view.swift
    sed -i '' 's/as? MetalLayer/as? CAMetalLayer/' "$view"
    have "$view" '        if let metalLayer = layer as? CAMetalLayer {'
    # The Cocoa code of mpv does not compile without Swift, and swiftc ignores MACOSX_DEPLOYMENT_TARGET.
    # libplacebo holds C++ code, which the C linker of libmpv does not pull the runtime for.
    # -Dprefer_static would also want static system libraries, which macOS does not have.
    LDFLAGS=-lc++ PKG_CONFIG="pkg-config --static" meson setup "$work/mpv/build" "$work/mpv" \
        --prefix="$prefix" --libdir=lib --buildtype=release \
        --default-library=shared --wrap-mode=nodownload \
        -Dauto_features=disabled -Dlibmpv=true -Dcplayer=false -Dgpl=true \
        -Dbuild-date=false -Dtests=false -Dmanpage-build=disabled \
        -Diconv=enabled -Dzlib=enabled -Dcocoa=enabled -Dgl=enabled -Dgl-cocoa=enabled \
        -Dvideotoolbox-gl=enabled -Dcoreaudio=enabled -Dswift-build=enabled \
        -Dmacos-10-15-4-features=enabled -Dmacos-11-features=enabled \
        -Dmacos-11-3-features=enabled -Dmacos-12-features=enabled \
        -Dswift-flags="-target $(uname -m)-apple-macosx$MACOSX_DEPLOYMENT_TARGET"
    have "$work/mpv/build/config.h" '#define HAVE_GL_COCOA 1' '#define HAVE_VIDEOTOOLBOX_GL 1' \
        '#define HAVE_COREAUDIO 1' '#define HAVE_ZLIB 1' '#define HAVE_ICONV 1'
    meson compile -C "$work/mpv/build"
    meson install -C "$work/mpv/build"
    collect_license mpv 0.42.0 GPL-2.0-or-later https://mpv.io "$work/mpv" LICENSE.GPL LICENSE.LGPL Copyright
    install_name_tool -id @executable_path/../Frameworks/libmpv.2.dylib "$prefix/lib/libmpv.2.dylib"
    # The Swift build adds the rpath of Xcode; the Swift runtime loads from /usr/lib/swift.
    local rpath
    while rpath=$(otool -l "$prefix/lib/libmpv.2.dylib" | awk '$1 == "path" && !seen { print $2; seen = 1 }') && [ -n "$rpath" ]; do
        install_name_tool -delete_rpath "$rpath" "$prefix/lib/libmpv.2.dylib"
    done
    codesign --force --sign - "$prefix/lib/libmpv.2.dylib"
}

steps=(dav1d openssl ffmpeg freetype fribidi harfbuzz libass libplacebo mpv)
seed=("$MACOSX_DEPLOYMENT_TARGET" "$(uname -m)")
run_steps

libmpv=$prefix/lib/libmpv.2.dylib
file "$libmpv"
ls -l "$libmpv"
if [ ! -s /etc/ssl/cert.pem ]; then
    echo "error: /etc/ssl/cert.pem, which OpenSSL verifies against, is missing" >&2
    exit 1
fi
otool -L "$libmpv"
if otool -L "$libmpv" | tail -n +2 | awk '{ print $1 }' | grep -vE '^(@executable_path/\.\./Frameworks/libmpv\.2\.dylib|/usr/lib/|/System/Library/)'; then
    echo "error: libmpv loads a library from outside the system" >&2
    exit 1
fi
minos=$(otool -l "$libmpv" | awk '/LC_BUILD_VERSION/ { build = 1 } build && $1 == "minos" { print $2; exit }')
echo "libmpv minimum macOS: $minos"
if [ "$minos" != "$MACOSX_DEPLOYMENT_TARGET" ]; then
    echo "error: libmpv targets macOS $minos instead of $MACOSX_DEPLOYMENT_TARGET" >&2
    exit 1
fi
