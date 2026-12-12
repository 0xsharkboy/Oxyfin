#!/usr/bin/env bash
# Usage: packaging/macos/build-libmpv.sh PREFIX
#
# Builds libmpv for the architecture of this Mac into PREFIX/lib/libmpv.2.dylib, with FFmpeg,
# libplacebo, libass and their dependencies linked in statically, for MACOSX_DEPLOYMENT_TARGET.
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

# fetch NAME URL SHA256: downloads, checks and unpacks a source into $work/NAME.
fetch() {
    local name=$1 url=$2 sha256=$3
    local archive=$work/$name.download
    curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$archive" "$url"
    if ! echo "$sha256  $archive" | shasum -a 256 -c - >/dev/null; then
        echo "error: SHA-256 mismatch for $url: got $(shasum -a 256 "$archive" | cut -d ' ' -f 1)" >&2
        exit 1
    fi
    mkdir -p "$work/$name"
    tar -xf "$archive" -C "$work/$name" --strip-components 1
}

meson_build() {
    local src=$1
    shift
    meson setup "$src/build" "$src" \
        --prefix="$prefix" --libdir=lib --buildtype=release \
        --default-library=static --wrap-mode=nodownload \
        -Dauto_features=disabled "$@"
    meson compile -C "$src/build"
    meson install -C "$src/build"
}

# have FILE LINE...: fails unless FILE holds every LINE, to catch a feature a build skipped quietly.
have() {
    local file=$1
    shift
    local line
    for line in "$@"; do
        if ! grep -qxF "$line" "$file"; then
            echo "error: $file lacks '$line'" >&2
            exit 1
        fi
    done
}

build_dav1d() {
    fetch dav1d https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz \
        ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e
    meson_build "$work/dav1d" -Denable_asm=true -Denable_tools=false -Denable_tests=false \
        -Denable_examples=false -Denable_docs=false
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
            --enable-securetransport --enable-videotoolbox --enable-audiotoolbox \
            --enable-libdav1d
        have config.h '#define CONFIG_SECURETRANSPORT 1' '#define CONFIG_VIDEOTOOLBOX 1' \
            '#define CONFIG_AUDIOTOOLBOX 1' '#define CONFIG_LIBDAV1D 1' '#define CONFIG_ZLIB 1'
        have config_components.h '#define CONFIG_TLS_PROTOCOL 1' '#define CONFIG_HTTPS_PROTOCOL 1' \
            '#define CONFIG_HLS_DEMUXER 1' '#define CONFIG_H264_VIDEOTOOLBOX_HWACCEL 1' \
            '#define CONFIG_HEVC_VIDEOTOOLBOX_HWACCEL 1' '#define CONFIG_LIBDAV1D_DECODER 1'
        make -j"$jobs"
        make install
    )
}

build_freetype() {
    fetch freetype https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz \
        93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5
    meson_build "$work/freetype" -Dzlib=internal -Dharfbuzz=disabled -Dbzip2=disabled \
        -Dpng=disabled -Dbrotli=disabled -Dtests=disabled
}

build_fribidi() {
    fetch fribidi https://github.com/fribidi/fribidi/releases/download/v1.0.18/fribidi-1.0.18.tar.xz \
        1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f
    meson_build "$work/fribidi" -Ddocs=false -Dbin=false -Dtests=false
}

build_harfbuzz() {
    fetch harfbuzz https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz \
        e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb
    meson_build "$work/harfbuzz" -Dfreetype=disabled -Dtests=disabled -Dutilities=disabled \
        -Draster=disabled -Dvector=disabled -Dgpu=disabled -Dsubset=disabled \
        -Ddocs=disabled -Dintrospection=disabled
}

build_libass() {
    fetch libass https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz \
        2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc
    meson_build "$work/libass" -Dcoretext=enabled -Dfontconfig=disabled -Ddirectwrite=disabled \
        -Dasm=enabled -Dlibunibreak=disabled -Dtest=disabled
    have "$work/libass/build/config.h" '#define CONFIG_CORETEXT 1'
}

build_libplacebo() {
    fetch libplacebo https://github.com/haasn/libplacebo/archive/refs/tags/v7.387.0.tar.gz \
        f9e62d3774a9c4cfd198ec3abaa88294aaade2e31c04d5ab02bcf4abc98b1df5
    # The submodules of v7.387.0, which the tag archive leaves out.
    fetch glad https://github.com/Dav1dde/glad/archive/73db193f853e2ee079bf3ca8a64aa2eaf6459043.tar.gz \
        33dbeae44d8315ece57e14eba4b1b4a02ac5406d1c4f49cd20048c91522a6b9a
    fetch jinja https://github.com/pallets/jinja/archive/15206881c006c79667fe5154fe80c01c65410679.tar.gz \
        b88a20dcc2e34072fcf4159325bc6c34cd4b29a81a8b83d15d2f28ba561da296
    fetch markupsafe https://github.com/pallets/markupsafe/archive/297fc8e356e6836a62087949245d09a28e9f1b13.tar.gz \
        da7c010c9c81a66ac73036558c1fcb6212b50482f43211cd1254035b94f82414
    fetch fast_float https://github.com/fastfloat/fast_float/archive/97b54ca9e75f5303507699d27c6b4f4efe4641a1.tar.gz \
        2b132274539286e41f37857cac22aa8441d21bd86d55de825a3342b149f66801
    # Its stubs include the Vulkan headers even without Vulkan.
    fetch Vulkan-Headers https://github.com/KhronosGroup/Vulkan-Headers/archive/74d8a6cb930c68ef617b202c3ff3c59d919e086b.tar.gz \
        75967a8288ff16044a86d1af462b96d2e75c435937efb75f2bb4102ab0382f29
    local module
    for module in glad jinja markupsafe fast_float Vulkan-Headers; do
        rm -rf "$work/libplacebo/3rdparty/$module"
        mv "$work/$module" "$work/libplacebo/3rdparty/$module"
    done
    meson_build "$work/libplacebo" -Dopengl=enabled -Dgl-proc-addr=enabled -Ddovi=enabled \
        -Dvulkan=disabled -Dd3d11=disabled -Dglslang=disabled -Dshaderc=disabled \
        -Dlcms=disabled -Dlibdovi=disabled -Dunwind=disabled -Dxxhash=disabled \
        -Ddemos=false -Dtests=false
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
    install_name_tool -id @executable_path/../Frameworks/libmpv.2.dylib "$prefix/lib/libmpv.2.dylib"
    # The Swift build adds the rpath of Xcode; the Swift runtime loads from /usr/lib/swift.
    local rpath
    while rpath=$(otool -l "$prefix/lib/libmpv.2.dylib" | awk '$1 == "path" && !seen { print $2; seen = 1 }') && [ -n "$rpath" ]; do
        install_name_tool -delete_rpath "$rpath" "$prefix/lib/libmpv.2.dylib"
    done
    codesign --force --sign - "$prefix/lib/libmpv.2.dylib"
}

steps=(dav1d ffmpeg freetype fribidi harfbuzz libass libplacebo mpv)
chain=$(printf '%s\n' "$MACOSX_DEPLOYMENT_TARGET" "$(uname -m)" "$(declare -f fetch meson_build)" | shasum -a 256)
for step in "${steps[@]}"; do
    chain=$(printf '%s\n' "$chain" "$(declare -f "build_$step")" | shasum -a 256 | cut -c 1-16)
    stamp=$prefix/stamps/$step-$chain
    if [ -f "$stamp" ]; then
        echo "$step: up to date"
        continue
    fi
    echo "$step: building"
    rm -f "$prefix/stamps/$step-"*
    "build_$step"
    touch "$stamp"
done

libmpv=$prefix/lib/libmpv.2.dylib
file "$libmpv"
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
