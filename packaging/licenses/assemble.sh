#!/usr/bin/env bash
# Usage: packaging/licenses/assemble.sh COMPONENTS_DIR OUT_DIR TARGET...
#
# Builds the licenses folder of a package in OUT_DIR: the folders of COMPONENTS_DIR (the
# licenses of the native libraries the package bundles, each with a COMPONENT file), the licenses
# of Oxyfin and of the Inter font it embeds, rust-crates/ for the TARGET triples, and
# THIRD-PARTY-NOTICES.txt, which lists them all.
set -euo pipefail

components=$1
out=$2
shift 2
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)

rm -rf "$out"
mkdir -p "$out"
cp -R "$components"/. "$out"/

version=$(cargo metadata --no-deps --format-version 1 --manifest-path "$root/Cargo.toml" | jq -r '.packages[] | select(.name == "oxyfin") | .version' | tr -d '\r')
mkdir -p "$out/oxyfin" "$out/inter"
cp "$root/LICENSE" "$out/oxyfin/LICENSE"
echo "oxyfin|$version|GPL-3.0-only|https://github.com/0xsharkboy/Oxyfin" >"$out/oxyfin/COMPONENT"
cp "$root/crates/oxyfin/ui/fonts/Inter-LICENSE.txt" "$out/inter/LICENSE.txt"
echo "Inter|4.1|OFL-1.1|https://rsms.me/inter/" >"$out/inter/COMPONENT"

"$here/crates.sh" "$out" "$@"
"$here/notices.sh" "$out"
