#!/usr/bin/env bash
# Usage: packaging/linux/build-libmpv.sh PREFIX
#
# Builds libmpv for x86_64 Linux into PREFIX/lib/libmpv.so.2, with FFmpeg, OpenSSL, libplacebo,
# libass and their dependencies linked in statically and hidden, plus the shared libva and
# libdisplay-info the AppImage bundles. Wayland, libdrm, PulseAudio, ALSA, X11, EGL and
# fontconfig come from the host at run time; the Wayland and libdrm built here are only linked
# against, at the oldest versions mpv accepts. Every source is pinned by version, URL and SHA-256,
# and each step is stamped as in packaging/libmpv/common.sh. Runs on the Ubuntu 22.04 image of
# the AppImage job, which installs the system packages it needs, meson and ninja.
set -euo pipefail

prefix=$1

mkdir -p "$prefix/stamps"
prefix=$(cd "$prefix" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
jobs=$(nproc)

# What this script builds comes first; the X11, audio, EGL and fontconfig headers come from the system.
export PKG_CONFIG_PATH=$prefix/lib/pkgconfig:$prefix/share/pkgconfig
export PATH=$prefix/bin:$PATH

# shellcheck source=packaging/libmpv/common.sh
source "$(dirname "$0")/../libmpv/common.sh"

meson_shared() {
    local src=$1
    shift
    meson setup "$src/build" "$src" \
        --prefix="$prefix" --libdir=lib --buildtype=release \
        --default-library=shared --wrap-mode=nodownload "$@"
    meson compile -C "$src/build"
    meson install -C "$src/build"
}

build_openssl() {
    fetch openssl https://github.com/openssl/openssl/releases/download/openssl-3.5.10/openssl-3.5.10.tar.gz \
        809c73022dfbda5dc7c6c6908cb838d59cbbace61c02f4e6b5cbf0b3c456ca03
    (
        cd "$work/openssl"
        # Without SSL_CERT_FILE or SSL_CERT_DIR, certificates are looked up in /etc/ssl/certs.
        ./Configure linux-x86_64 --prefix="$prefix" --libdir=lib --openssldir=/etc/ssl \
            no-shared no-module no-tests no-docs no-apps -fPIC
        make -j"$jobs"
        make install_sw
        collect_license openssl 3.5.10 Apache-2.0 https://www.openssl.org "$work/openssl" LICENSE.txt
    )
}

build_nv_codec_headers() {
    fetch nv-codec-headers https://github.com/FFmpeg/nv-codec-headers/releases/download/n12.1.14.0/nv-codec-headers-12.1.14.0.tar.gz \
        62b30ab37e4e9be0d0c5b37b8fee4b094e38e570984d56e1135a6b6c2c164c9f
    make -C "$work/nv-codec-headers" PREFIX="$prefix" install
    mkdir -p "$prefix/share/licenses/nv-codec-headers"
    # The tarball has no license file: the MIT notice heads each header.
    sed -n "1,/\*\//p" "$work/nv-codec-headers/include/ffnvcodec/dynlink_loader.h" >"$prefix/share/licenses/nv-codec-headers/LICENSE"
    echo "nv-codec-headers|12.1.14.0|MIT|https://github.com/FFmpeg/nv-codec-headers" >"$prefix/share/licenses/nv-codec-headers/COMPONENT"
}

build_wayland() {
    fetch wayland https://gitlab.freedesktop.org/wayland/wayland/uploads/99dba2bcc10368401c96cacd89875a1b/wayland-1.23.0.tar.xz \
        05b3e1574d3e67626b5974f862f36b5b427c7ceeb965cb36a4e6c2d342e45ab2
    meson_shared "$work/wayland" -Dtests=false -Ddocumentation=false -Ddtd_validation=false
}

build_wayland_protocols() {
    fetch wayland-protocols https://gitlab.freedesktop.org/-/project/2891/uploads/5cae943e1b8a6bebc54465df95c94acf/wayland-protocols-1.38.tar.xz \
        ff17292c05159d2b20ce6cacfe42d7e31a28198fa1429a769b03af7c38581dbe
    meson_shared "$work/wayland-protocols" -Dtests=false
    collect_license wayland-protocols 1.38 MIT https://gitlab.freedesktop.org/wayland/wayland-protocols "$work/wayland-protocols" COPYING
}

build_libdrm() {
    fetch libdrm https://dri.freedesktop.org/libdrm/libdrm-2.4.114.tar.xz \
        3049cf843a47d12e5eeefbc3be3496d782fa09f42346bf0b7defe3d1e598d026
    meson_shared "$work/libdrm" -Dauto_features=disabled -Dtests=false
}

build_libdisplay_info() {
    fetch libdisplay-info https://gitlab.freedesktop.org/emersion/libdisplay-info/uploads/e392a65bf1e7e631def7bfa513f33e49/libdisplay-info-0.2.0.tar.xz \
        5a2f002a16f42dd3540c8846f80a90b8f4bdcd067a94b9d2087bc2feae974176
    meson_shared "$work/libdisplay-info"
    collect_license libdisplay-info 0.2.0 MIT https://gitlab.freedesktop.org/emersion/libdisplay-info "$work/libdisplay-info" LICENSE
}

build_libva() {
    fetch libva https://github.com/intel/libva/releases/download/2.24.1/libva-2.24.1.tar.bz2 \
        eec6050b52876f229bd35e9df17cd31a06785e18e6f7990c445b584628483d67
    # The drivers come from the host: Debian and Ubuntu, Fedora and openSUSE (with RPM Fusion's), Arch, NixOS.
    local drivers=/usr/lib/x86_64-linux-gnu/dri:/usr/lib64/dri:/usr/lib64/dri-nonfree:/usr/lib64/dri-freeworld
    drivers=$drivers:/usr/lib/dri:/run/opengl-driver/lib/dri
    meson_shared "$work/libva" -Ddriverdir="$drivers" -Dwith_x11=yes -Dwith_wayland=yes \
        -Dwith_glx=no -Dwith_win32=no -Denable_docs=false
    collect_license libva 2.24.1 MIT https://github.com/intel/libva "$work/libva" COPYING
}

build_ffmpeg() {
    fetch ffmpeg https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz \
        1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433
    (
        cd "$work/ffmpeg"
        ./configure --prefix="$prefix" --pkg-config-flags=--static \
            --enable-static --disable-shared --enable-pic --disable-debug \
            --disable-autodetect --disable-programs --disable-doc --disable-avdevice \
            --disable-encoders --disable-muxers \
            --enable-pthreads --enable-zlib --enable-bzlib --enable-iconv \
            --enable-openssl --enable-vaapi --enable-ffnvcodec --enable-nvdec \
            --enable-libdav1d
        have config.h '#define CONFIG_OPENSSL 1' '#define CONFIG_VAAPI 1' '#define CONFIG_NVDEC 1' \
            '#define CONFIG_LIBDAV1D 1' '#define CONFIG_ZLIB 1'
        have config_components.h '#define CONFIG_TLS_PROTOCOL 1' '#define CONFIG_HTTPS_PROTOCOL 1' \
            '#define CONFIG_HLS_DEMUXER 1' '#define CONFIG_H264_VAAPI_HWACCEL 1' \
            '#define CONFIG_HEVC_VAAPI_HWACCEL 1' '#define CONFIG_AV1_VAAPI_HWACCEL 1' \
            '#define CONFIG_VP9_VAAPI_HWACCEL 1' '#define CONFIG_H264_NVDEC_HWACCEL 1' \
            '#define CONFIG_HEVC_NVDEC_HWACCEL 1' '#define CONFIG_LIBDAV1D_DECODER 1'
        make -j"$jobs"
        make install
        collect_license ffmpeg 9.1 LGPL-2.1-or-later https://ffmpeg.org "$work/ffmpeg" COPYING.LGPLv2.1 LICENSE.md
    )
}

build_libass() {
    fetch libass https://github.com/libass/libass/releases/download/0.17.5/libass-0.17.5.tar.xz \
        2dca25c0e0c837ddf00b52011b3f82cac1e4ddd3ad018227806b0c2288864acc
    meson_build "$work/libass" -Dfontconfig=enabled -Dcoretext=disabled -Ddirectwrite=disabled \
        -Dasm=enabled -Dlibunibreak=disabled -Dtest=disabled
    have "$work/libass/build/config.h" '#define CONFIG_FONTCONFIG 1'
    collect_license libass 0.17.5 ISC https://github.com/libass/libass "$work/libass" COPYING
}

build_mpv() {
    fetch mpv https://github.com/mpv-player/mpv/archive/refs/tags/v0.42.0.tar.gz \
        bcfebbfa2b65a6d88dc97ea18117831072373e38b5785a2afb874ed4df5070dd
    # The static libraries stay private to libmpv, so they never interpose on the host's FreeType or OpenSSL.
    # libplacebo holds C++ code, which the C linker of libmpv does not pull the runtime for.
    # Oxyfin draws through the render API, so mpv needs none of its own OpenGL windows (plain-gl).
    local ldflags="-Wl,--exclude-libs,ALL -Wl,--push-state,--no-as-needed -lstdc++ -Wl,--pop-state"
    LDFLAGS=$ldflags PKG_CONFIG="pkg-config --static" meson setup "$work/mpv/build" "$work/mpv" \
        --prefix="$prefix" --libdir=lib --buildtype=release \
        --default-library=shared --wrap-mode=nodownload \
        -Dauto_features=disabled -Dlibmpv=true -Dcplayer=false -Dgpl=true \
        -Dbuild-date=false -Dtests=false -Dmanpage-build=disabled \
        -Diconv=enabled -Dzlib=enabled -Dgl=enabled -Dplain-gl=enabled -Degl=enabled \
        -Dx11=enabled -Dwayland=enabled -Ddrm=enabled \
        -Dvaapi=enabled -Dvaapi-drm=enabled -Dvaapi-wayland=enabled -Dvaapi-x11=enabled \
        -Dcuda-hwaccel=enabled -Dcuda-interop=enabled \
        -Dpulse=enabled -Dalsa=enabled
    have "$work/mpv/build/config.h" '#define HAVE_GL 1' '#define HAVE_EGL 1' \
        '#define HAVE_VAAPI 1' '#define HAVE_VAAPI_WAYLAND 1' '#define HAVE_VAAPI_X11 1' \
        '#define HAVE_VAAPI_DRM 1' '#define HAVE_DMABUF_INTEROP_GL 1' \
        '#define HAVE_CUDA_HWACCEL 1' '#define HAVE_CUDA_INTEROP 1' \
        '#define HAVE_PULSE 1' '#define HAVE_ALSA 1' '#define HAVE_ZLIB 1' '#define HAVE_ICONV 1'
    meson compile -C "$work/mpv/build"
    meson install -C "$work/mpv/build"
    collect_license mpv 0.42.0 GPL-2.0-or-later https://mpv.io "$work/mpv" LICENSE.GPL LICENSE.LGPL Copyright
}

steps=(openssl nv_codec_headers wayland wayland_protocols libdrm libdisplay_info libva
    dav1d ffmpeg freetype fribidi harfbuzz libass libplacebo mpv)
seed=(linux "$(uname -m)")
run_steps

libmpv=$prefix/lib/libmpv.so.2
file "$libmpv"
readelf -d "$libmpv" | grep -E 'NEEDED|SONAME|FLAGS'
exported=$(nm -D --defined-only "$libmpv" | awk '{ print $3 }' | grep -vE '^(mpv_|_init$|_fini$|__bss_start$|_edata$|_end$)' || true)
if [ -n "$exported" ]; then
    echo "error: libmpv exports more than the mpv API:" >&2
    echo "$exported" | head -n 20 >&2
    exit 1
fi
if readelf -d "$libmpv" | grep -qE 'FLAGS.*\bNOW\b'; then
    echo "error: libmpv binds every symbol at load, so an older host libwayland or libdrm would stop it" >&2
    exit 1
fi
