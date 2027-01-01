#!/usr/bin/env bash
# Usage: packaging/linux/appimage.sh BINARY LIBMPV_PREFIX VERSION OUT_DIR
#
# Builds OUT_DIR/oxyfin-VERSION-linux-x86_64.AppImage around the release BINARY and the libmpv
# that build-libmpv.sh left in LIBMPV_PREFIX. linuxdeploy copies the libraries they need, except
# those of the AppImage excludelist and the few below, which every desktop provides and which
# must match the host. It adds the licenses of everything bundled under usr/share/licenses/oxyfin.
# It fails if a bundled file needs a newer glibc than the floor of the build image. appimagetool then packs the AppDir behind a pinned type 2 runtime, which mounts the
# image with FUSE or, with --appimage-extract-and-run, runs it without. It embeds the update
# information of the GitHub releases and, through zsyncmake, writes the .zsync file next to the
# AppImage, so that AppImageUpdate and Gear Lever download only the differences.
set -euo pipefail

binary=$1
libmpv_prefix=$2
version=$3
out_dir=$4

root=$(cd "$(dirname "$0")/../.." && pwd)
app_id=io.github._0xsharkboy.Oxyfin
glibc_floor=2.35

mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)
libmpv_prefix=$(cd "$libmpv_prefix" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# fetch_tool NAME URL SHA256: downloads and checks an executable into $work/NAME.
fetch_tool() {
    local name=$1 url=$2 sha256=$3
    curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$work/$name" "$url"
    if ! echo "$sha256  $work/$name" | sha256sum -c - >/dev/null; then
        echo "error: SHA-256 mismatch for $url: got $(sha256sum "$work/$name" | cut -d ' ' -f 1)" >&2
        exit 1
    fi
    chmod +x "$work/$name"
}

fetch_tool linuxdeploy https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage \
    c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d
fetch_tool appimagetool https://github.com/AppImage/appimagetool/releases/download/1.9.1/appimagetool-x86_64.AppImage \
    ed4ce84f0d9caff66f50bcca6ff6f35aae54ce8135408b3fa33abfc3cb384eb0
# packaging/linux/licenses/appimage-runtime names this release and what it links: update both together.
fetch_tool runtime https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-x86_64 \
    2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d
# The tools are AppImages themselves, and build containers have no FUSE.
export APPIMAGE_EXTRACT_AND_RUN=1

appdir=$work/AppDir
install -Dm644 "$root/data/$app_id.metainfo.xml" "$appdir/usr/share/metainfo/$app_id.metainfo.xml"

# The session bus and the sound server's client must be the host's own.
host_libraries=('libdbus-1.so*' 'libpulse.so*' 'libpulse-simple.so*')
excludes=()
for pattern in "${host_libraries[@]}"; do
    excludes+=("--exclude-library=$pattern")
done
# winit opens it at runtime under X11, so no NEEDED entry names it. It shares private structures with
# libxkbcommon, so both are bundled from the same build.
xkbcommon_x11=libxkbcommon-x11.so.0
xkbcommon_x11_path=$(ldconfig -p | awk -v name="$xkbcommon_x11" '$1 == name && !path { path = $NF } END { print path }')
LD_LIBRARY_PATH=$libmpv_prefix/lib "$work/linuxdeploy" --appdir "$appdir" \
    --executable "$binary" \
    --library "${xkbcommon_x11_path:?$xkbcommon_x11 is not installed}" \
    --desktop-file "$root/data/$app_id.desktop" \
    --icon-file "$root/data/$app_id.svg" \
    --custom-apprun "$root/packaging/linux/AppRun" \
    "${excludes[@]}"

# linuxdeploy also copies what the excluded libraries need, such as the libsystemd of libpulse,
# which would then shadow the host's copy: keep only what the binary and
# libxkbcommon-x11 reach through bundled files.
declare -A reached=([$xkbcommon_x11]=1)
queue=("$appdir/usr/bin/oxyfin" "$appdir/usr/lib/$xkbcommon_x11")
while [ "${#queue[@]}" -gt 0 ]; do
    file=${queue[0]}
    queue=("${queue[@]:1}")
    while IFS= read -r name; do
        if [ -e "$appdir/usr/lib/$name" ] && [ -z "${reached[$name]:-}" ]; then
            reached[$name]=1
            queue+=("$appdir/usr/lib/$name")
        fi
    done < <(readelf -d "$file" | sed -n 's/.*(NEEDED).*\[\(.*\)\]$/\1/p')
done
for library in "$appdir"/usr/lib/*; do
    if [ -z "${reached[${library##*/}]:-}" ]; then
        echo "removing ${library##*/}, which only host libraries need"
        rm "$library"
    fi
done

# The licenses of what the package holds: the sources libmpv was built from, the AppImage runtime, and,
# for each other bundled library, the copyright file of the Debian package it came from.
components=$work/components
cp -R "$libmpv_prefix/share/licenses" "$components"
cp -R "$root/packaging/linux/licenses/." "$components/"
for library in "$appdir"/usr/lib/*; do
    name=${library##*/}
    if [ -d "$library" ] || [ -e "$libmpv_prefix/lib/$name" ]; then
        continue
    fi
    path=$(ldconfig -p | awk -v name="$name" '$1 == name { print $NF }')
    path=${path%%$'\n'*}
    real=$(realpath "${path:?$name is not a system library}")
    package=
    for candidate in "$real" "${real#/usr}" "$path"; do
        package=$(dpkg-query -S "$candidate" 2>/dev/null | head -n 1 | cut -d : -f 1 || true)
        if [ -n "$package" ]; then
            break
        fi
    done
    if [ -z "$package" ]; then
        echo "error: no Debian package owns $name ($real)" >&2
        exit 1
    fi
    copyright=/usr/share/doc/$package/copyright
    if [ ! -s "$copyright" ]; then
        echo "error: $name comes from $package, which has no $copyright" >&2
        exit 1
    fi
    mkdir -p "$components/debian-$package"
    cp "$copyright" "$components/debian-$package/copyright"
    echo "$package|$(dpkg-query -W -f '${Version}' "$package")|see copyright|https://packages.ubuntu.com/jammy/$package" >"$components/debian-$package/COMPONENT"
done
"$root/packaging/licenses/assemble.sh" "$components" "$appdir/usr/share/licenses/oxyfin" x86_64-unknown-linux-gnu

echo "bundled libraries:"
(cd "$appdir/usr/lib" && ls -l)

failed=0
if ! ldd "$appdir/usr/bin/oxyfin" | grep -qE "libmpv\.so\.2 => $appdir/usr/(bin/\.\./)?lib/libmpv\.so\.2"; then
    echo "error: oxyfin does not load the bundled libmpv" >&2
    ldd "$appdir/usr/bin/oxyfin" >&2
    failed=1
fi
for library in libwayland-client.so libdrm.so libasound.so libGL.so libEGL.so libX11.so libc.so libstdc++.so \
    libdbus-1.so libpulse.so libpulsecommon libsystemd.so; do
    if compgen -G "$appdir/usr/lib/$library*" >/dev/null; then
        echo "error: $library is bundled, but must come from the host" >&2
        failed=1
    fi
done
echo "newest glibc and libstdc++ versions each file needs:"
while IFS= read -r -d '' file; do
    if ! file -b "$file" | grep -q '^ELF'; then
        continue
    fi
    glibc=$(objdump -T "$file" | grep -oE 'GLIBC_[0-9.]+' | sed 's/GLIBC_//' | sort -uV | tail -n 1 || true)
    glibcxx=$(objdump -T "$file" | grep -oE 'GLIBCXX_[0-9.]+' | sort -uV | tail -n 1 || true)
    echo "  ${file#"$appdir/"}: glibc ${glibc:-none} ${glibcxx}"
    if [ -n "$glibc" ] && [ "$(printf '%s\n' "$glibc" "$glibc_floor" | sort -V | tail -n 1)" != "$glibc_floor" ]; then
        echo "error: ${file#"$appdir/"} needs glibc $glibc, newer than $glibc_floor" >&2
        failed=1
    fi
done < <(find "$appdir/usr" -type f -print0)
if [ "$failed" -ne 0 ]; then
    exit 1
fi

appimage=$out_dir/oxyfin-$version-linux-x86_64.AppImage
update_information='gh-releases-zsync|0xsharkboy|Oxyfin|latest|oxyfin-*-linux-x86_64.AppImage.zsync'
# appimagetool writes the .zsync file to the working directory.
(cd "$out_dir" && ARCH=x86_64 "$work/appimagetool" --runtime-file "$work/runtime" --updateinformation "$update_information" "$appdir" "$appimage")
if [ ! -f "$appimage.zsync" ]; then
    echo "error: appimagetool wrote no $(basename "$appimage").zsync, is zsyncmake installed?" >&2
    exit 1
fi
ls -l "$appimage" "$appimage.zsync"
