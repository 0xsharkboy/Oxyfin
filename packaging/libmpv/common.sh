# shellcheck shell=bash disable=SC2154
# Shared core of packaging/macos/build-libmpv.sh and packaging/linux/build-libmpv.sh, which source it
# after setting prefix, work and jobs. It holds the steps both systems build the same way, each
# pinned by version, URL and SHA-256, and run_steps, which skips the steps a cached prefix holds.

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

# collect_license NAME VERSION SPDX URL SRC FILE...: copies the license FILEs of the source tree SRC into
# $prefix/share/licenses/NAME, with a COMPONENT line that packaging/licenses/notices.sh lists. It fails when
# a file is missing, so a source that moves its license is noticed at the next build.
collect_license() {
    local name=$1 version=$2 spdx=$3 url=$4 src=$5 file
    shift 5
    local dir=$prefix/share/licenses/$name
    rm -rf "$dir"
    mkdir -p "$dir"
    for file in "$@"; do
        cp "$src/$file" "$dir/"
    done
    printf "%s|%s|%s|%s\n" "$name" "$version" "$spdx" "$url" >"$dir/COMPONENT"
}

build_dav1d() {
    fetch dav1d https://downloads.videolan.org/pub/videolan/dav1d/1.5.5/dav1d-1.5.5.tar.xz \
        ca96b1d0ba3f01f55de7231d775892b64994ba061aaeeaaa4f662a390b3abf9e
    meson_build "$work/dav1d" -Denable_asm=true -Denable_tools=false -Denable_tests=false \
        -Denable_examples=false -Denable_docs=false
    collect_license dav1d 1.5.5 BSD-2-Clause https://code.videolan.org/videolan/dav1d "$work/dav1d" COPYING
}

build_freetype() {
    fetch freetype https://download.savannah.gnu.org/releases/freetype/freetype-2.15.0.tar.xz \
        93cd47eb719c325107f2d3cf087d06299e944c3b48a40b55537302304dea1dd5
    meson_build "$work/freetype" -Dzlib=internal -Dharfbuzz=disabled -Dbzip2=disabled \
        -Dpng=disabled -Dbrotli=disabled -Dtests=disabled
    collect_license freetype 2.15.0 "FTL OR GPL-2.0-or-later (with zlib code under the zlib license)" https://freetype.org \
        "$work/freetype" LICENSE.TXT docs/FTL.TXT docs/GPLv2.TXT
}

build_fribidi() {
    fetch fribidi https://github.com/fribidi/fribidi/releases/download/v1.0.18/fribidi-1.0.18.tar.xz \
        1de5e8073d035388b71d0b2d452b1da1f8caeea8a7702997b401fe1b6250727f
    meson_build "$work/fribidi" -Ddocs=false -Dbin=false -Dtests=false
    collect_license fribidi 1.0.18 LGPL-2.1-or-later https://github.com/fribidi/fribidi "$work/fribidi" COPYING
}

build_harfbuzz() {
    fetch harfbuzz https://github.com/harfbuzz/harfbuzz/releases/download/15.2.0/harfbuzz-15.2.0.tar.xz \
        e2ec49090744383cdbe7df808c1cedaafba06a97be8dc4211fe546ba585f12cb
    meson_build "$work/harfbuzz" -Dfreetype=disabled -Dtests=disabled -Dutilities=disabled \
        -Draster=disabled -Dvector=disabled -Dgpu=disabled -Dsubset=disabled \
        -Ddocs=disabled -Dintrospection=disabled
    collect_license harfbuzz 15.2.0 MIT https://github.com/harfbuzz/harfbuzz "$work/harfbuzz" COPYING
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
    collect_license libplacebo 7.387.0 LGPL-2.1-or-later https://code.videolan.org/videolan/libplacebo "$work/libplacebo" LICENSE
    collect_license fast_float 97b54ca "Apache-2.0 OR MIT OR BSL-1.0" https://github.com/fastfloat/fast_float \
        "$work/libplacebo/3rdparty/fast_float" LICENSE-APACHE LICENSE-MIT LICENSE-BOOST
    collect_license glad 73db193 MIT https://github.com/Dav1dde/glad "$work/libplacebo/3rdparty/glad" LICENSE
    collect_license Vulkan-Headers 74d8a6c "Apache-2.0 OR MIT" https://github.com/KhronosGroup/Vulkan-Headers \
        "$work/libplacebo/3rdparty/Vulkan-Headers" LICENSE.md LICENSES/Apache-2.0.txt LICENSES/MIT.txt
}

# run_steps: runs build_STEP for each STEP of the steps array. Each step leaves a stamp in
# prefix/stamps that covers its sources, its flags, the seed array and every step before it,
# so a cached prefix only rebuilds what changed.
run_steps() {
    local chain step stamp
    chain=$(printf '%s\n' "${seed[@]}" "$(declare -f fetch meson_build)" | shasum -a 256)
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
}
