#!/usr/bin/env bash
# Usage: packaging/macos/bundle.sh BINARY VERSION OUT_DIR
#
# Builds Oxyfin.app around the release BINARY, with libmpv and every Homebrew library it
# loads copied into Contents/Frameworks, signs it ad hoc and packs it into
# OUT_DIR/oxyfin-VERSION-macos-ARCH.dmg. Needs Homebrew with mpv, dylibbundler and librsvg.
set -euo pipefail

binary=$1
version=$2
out_dir=$3

root=$(cd "$(dirname "$0")/../.." && pwd)
arch=$(uname -m)
brew_prefix=$(brew --prefix)
app_id=io.github._0xsharkboy.Oxyfin

mkdir -p "$out_dir"
out_dir=$(cd "$out_dir" && pwd)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

app=$work/Oxyfin.app
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$app/Contents/Frameworks"
cp "$binary" "$app/Contents/MacOS/oxyfin"
chmod 755 "$app/Contents/MacOS/oxyfin"

iconset=$work/Oxyfin.iconset
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
    rsvg-convert -w "$size" -h "$size" "$root/data/$app_id.svg" -o "$iconset/icon_${size}x${size}.png"
    double=$((size * 2))
    rsvg-convert -w "$double" -h "$double" "$root/data/$app_id.svg" -o "$iconset/icon_${size}x${size}@2x.png"
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/Oxyfin.icns"

dylibbundler -od -b -cd \
    -x "$app/Contents/MacOS/oxyfin" \
    -d "$app/Contents/Frameworks" \
    -p @executable_path/../Frameworks/ \
    -s "$brew_prefix/lib" </dev/null

machos=()
while IFS= read -r -d '' file; do
    if file -b "$file" | grep -q 'Mach-O'; then
        machos+=("$file")
    fi
done < <(find "$app/Contents" -type f -print0)

rpaths_of() {
    otool -l "$1" | awk '$1 == "cmd" && $2 == "LC_RPATH" { rpath = 1 } rpath && $1 == "path" { print $2; rpath = 0 }'
}

# dylibbundler leaves duplicate rpaths, which dyld refuses; nothing loads through @rpath any more.
for file in "${machos[@]}"; do
    while rpath=$(rpaths_of "$file" | head -n 1) && [ -n "$rpath" ]; do
        install_name_tool -delete_rpath "$rpath" "$file"
    done
done

leaks=0
for file in "${machos[@]}"; do
    deps=$(otool -L "$file" | tail -n +2 | awk '{ print $1 }')
    if grep -E '^(/usr/local|/opt/homebrew|@rpath|@loader_path)' <<<"$deps"; then
        echo "error: $file still loads a library outside the bundle" >&2
        leaks=1
    fi
    while IFS= read -r dep; do
        case "$dep" in
            @executable_path/*)
                if [ ! -f "$app/Contents/MacOS/${dep#@executable_path/}" ]; then
                    echo "error: $file loads $dep, which is not in the bundle" >&2
                    leaks=1
                fi
                ;;
        esac
    done <<<"$deps"
    if otool -l "$file" | grep -A2 LC_RPATH | grep -E 'path (/usr/local|/opt/homebrew)'; then
        echo "error: $file keeps a Homebrew rpath" >&2
        leaks=1
    fi
done
if [ "$leaks" -ne 0 ]; then
    exit 1
fi

minimum_of() {
    otool -l "$1" | awk '/LC_BUILD_VERSION/ { build = 1 } build && $1 == "minos" { print $2; build = 0 }
        /LC_VERSION_MIN_MACOSX/ { old = 1 } old && $1 == "version" { print $2; old = 0 }'
}

echo "minimum macOS of each file:"
for file in "${machos[@]}"; do
    echo "  $(minimum_of "$file") ${file#"$app/Contents/"}"
done | sort -V
# Homebrew builds its libraries for the macOS of the machine, which sets the oldest one the app runs on.
minimum=$(for file in "${machos[@]}"; do minimum_of "$file"; done | sort -V | tail -n 1)
echo "minimum macOS: $minimum"

sed -e "s/@VERSION@/$version/g" -e "s/@MINIMUM@/$minimum/g" -e "s/@APP_ID@/$app_id/g" \
    "$root/packaging/macos/Info.plist.in" >"$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"

codesign --force --deep --sign - "$app"
codesign --verify --deep --strict --verbose=2 "$app"

echo "bundled libraries:"
ls "$app/Contents/Frameworks"
otool -L "$app/Contents/MacOS/oxyfin"

stage=$work/dmg
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
dmg=$out_dir/oxyfin-$version-macos-$arch.dmg
rm -f "$dmg"
# hdiutil sometimes fails with "Resource busy" on hosted runners; a retry clears it.
for attempt in 1 2 3; do
  if hdiutil create -volname Oxyfin -srcfolder "$stage" -ov -format UDZO "$dmg"; then
    break
  fi
  if [ "$attempt" = 3 ]; then
    exit 1
  fi
  sleep $((attempt * 10))
done
echo "$dmg"
