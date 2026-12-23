#!/usr/bin/env bash
# Usage: packaging/macos/bundle.sh BINARY LIBMPV LICENSES VERSION OUT_DIR
#
# Builds Oxyfin.app around the universal release BINARY and the universal LIBMPV from
# build-libmpv.sh, with the third-party notices (the LICENSES folder of build-libmpv.sh,
# the licenses of Oxyfin and of its Rust crates and THIRD-PARTY-NOTICES.txt) in Contents/Resources/licenses,
# checks that every Mach-O file holds both architectures and loads nothing from outside the
# bundle or the system, signs it ad hoc and packs it into
# OUT_DIR/oxyfin-VERSION-macos-universal.dmg. Needs librsvg.
set -euo pipefail

binary=$1
libmpv=$2
licenses=$3
version=$4
out_dir=$5

root=$(cd "$(dirname "$0")/../.." && pwd)
app_id=io.github._0xsharkboy.Oxyfin
archs="x86_64 arm64"
libmpv_path=@executable_path/../Frameworks/libmpv.2.dylib

mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app=$work/Oxyfin.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Frameworks"
cp "$binary" "$app/Contents/MacOS/oxyfin"
cp "$libmpv" "$app/Contents/Frameworks/libmpv.2.dylib"
chmod 755 "$app/Contents/MacOS/oxyfin" "$app/Contents/Frameworks/libmpv.2.dylib"
"$root/packaging/licenses/assemble.sh" "$licenses" "$app/Contents/Resources/licenses" aarch64-apple-darwin x86_64-apple-darwin
for file in THIRD-PARTY-NOTICES.txt oxyfin/LICENSE inter/LICENSE.txt rust-crates/INDEX.txt openssl/LICENSE.txt \
    ffmpeg/COPYING.LGPLv2.1 mpv/LICENSE.GPL dav1d/COPYING libplacebo/LICENSE freetype/FTL.TXT; do
    test -s "$app/Contents/Resources/licenses/$file"
done

iconset=$work/Oxyfin.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    rsvg-convert -w "$size" -h "$size" "$root/data/$app_id.svg" -o "$iconset/icon_${size}x${size}.png"
    double=$((size * 2))
    rsvg-convert -w "$double" -h "$double" "$root/data/$app_id.svg" -o "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Oxyfin.icns"

machos=()
while IFS= read -r -d '' file; do
    if file -b "$file" | grep -q 'Mach-O'; then
        machos+=("$file")
    fi
done < <(find "$app/Contents" -type f -print0)

minimum_of() {
    otool -arch all -l "$1" | awk '/LC_BUILD_VERSION/ { build = 1 } build && $1 == "minos" { print $2; build = 0 }
        /LC_VERSION_MIN_MACOSX/ { old = 1 } old && $1 == "version" { print $2; old = 0 }'
}

failed=0
echo "architectures and minimum macOS of each file:"
for file in "${machos[@]}"; do
    name=${file#"$app/Contents/"}
    found=$(lipo -archs "$file")
    echo "  $name: $found, macOS $(minimum_of "$file" | sort -uV | paste -sd ' ' -)"
    for arch in $archs; do
        if ! grep -qw "$arch" <<<"$found"; then
            echo "error: $name lacks $arch" >&2
            failed=1
        fi
    done
    while IFS= read -r dep; do
        case "$dep" in
            /usr/lib/* | /System/Library/*) ;;
            @executable_path/*)
                if [ ! -f "$app/Contents/MacOS/${dep#@executable_path/}" ]; then
                    echo "error: $name loads $dep, which is not in the bundle" >&2
                    failed=1
                fi
                ;;
            *)
                echo "error: $name loads $dep, outside the bundle and the system" >&2
                failed=1
                ;;
        esac
    done < <(otool -arch all -L "$file" | grep -E '^[[:space:]]' | awk '{ print $1 }' | sort -u)
    if otool -arch all -l "$file" | grep -q LC_RPATH; then
        echo "error: $name keeps an rpath" >&2
        failed=1
    fi
done
if ! otool -arch all -L "$app/Contents/MacOS/oxyfin" | grep -qF "$libmpv_path"; then
    echo "error: oxyfin does not load $libmpv_path" >&2
    failed=1
fi
if [ "$failed" -ne 0 ]; then
    exit 1
fi

minimum=$(for file in "${machos[@]}"; do minimum_of "$file"; done | sort -V | tail -n 1)
echo "minimum macOS: $minimum"
if [ -n "${MACOSX_DEPLOYMENT_TARGET:-}" ] && [ "$minimum" != "$MACOSX_DEPLOYMENT_TARGET" ]; then
    echo "error: the app needs macOS $minimum instead of $MACOSX_DEPLOYMENT_TARGET" >&2
    exit 1
fi

sed -e "s/@VERSION@/$version/g" -e "s/@MINIMUM@/$minimum/g" -e "s/@APP_ID@/$app_id/g" \
    "$root/packaging/macos/Info.plist.in" >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

codesign --force --sign - "$app/Contents/Frameworks/libmpv.2.dylib"
codesign --force --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"

stage=$work/dmg
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
dmg=$out_dir/oxyfin-$version-macos-universal.dmg
rm -f "$dmg"
# Left to itself, hdiutil can make the volume too small for its content.
size=$(($(du -sm "$stage" | cut -f1) * 5 / 4 + 16))
# hdiutil sometimes fails with "Resource busy" on hosted runners; a retry clears it.
for attempt in 1 2 3; do
    if hdiutil create -volname Oxyfin -srcfolder "$stage" -size "${size}m" -ov -format UDZO "$dmg"; then
        break
    fi
    if [ "$attempt" = 3 ]; then
        exit 1
    fi
    sleep $((attempt * 10))
done
ls -l "$dmg"
