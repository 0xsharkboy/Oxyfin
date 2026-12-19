#!/usr/bin/env bash
# Usage: packaging/licenses/crates.sh OUT_DIR TARGET...
#
# Writes OUT_DIR/rust-crates/INDEX.txt, which lists the name, version, license expression and
# repository of every third-party crate that Oxyfin links into its binary for any of the TARGET
# triples, and copies the license, copying and notice files of each crate's sources next to it,
# in OUT_DIR/rust-crates/NAME-VERSION. Build-only and test-only crates are left out. Needs cargo
# and jq, and fetches the crate sources if they are missing.
set -euo pipefail

out=$1
shift
root=$(cd "$(dirname "$0")/../.." && pwd)
crates=$out/rust-crates
rm -rf "$crates"
mkdir -p "$crates"

# cargo tree names the crates the oxyfin package links for a target, with the features the build uses;
# cargo metadata gives their license, repository and source directory, without the workspace itself.
# Fields are separated by the unit separator, which read does not collapse when a field is empty:
# name, version, license, repository, source directory.
# shellcheck disable=SC2016
program='
  . as $m
  | ($wanted | split("\n")) as $names
  | $m.packages[]
  | select([.name, .version] | join(" ") | IN($names[]))
  | select(.id as $id | $m.workspace_members | index($id) | not)
  | [.name, .version, (.license // "see its license file"), (.repository // ""),
     (.manifest_path | gsub("\\\\"; "/") | sub("/[^/]*$"; ""))]
  | map(tostring) | join("\u001f")'

metadata=$(mktemp)
trap 'rm -f "$metadata"' EXIT
cargo metadata --locked --format-version 1 --manifest-path "$root/Cargo.toml" >"$metadata"

rows=$(
    for target in "$@"; do
        wanted=$(cargo tree --locked --manifest-path "$root/Cargo.toml" -p oxyfin --features update-check \
            -e normal --target "$target" --prefix none --format '{p}' | tr -d '\r' | sed -E 's/^([^ ]+) v([^ ]+).*/\1 \2/' | sort -u)
        jq -r --arg wanted "$wanted" "$program" "$metadata" | tr -d '\r'
    done | sort -u
)

shopt -s nullglob nocaseglob
count=0
without=()
while IFS=$'\037' read -r name version license repository dir; do
    if command -v cygpath >/dev/null 2>&1; then
        dir=$(cygpath -u "$dir")
    fi
    if [ ! -d "$dir" ]; then
        echo "error: the sources of $name $version are not in $dir" >&2
        exit 1
    fi
    copied=0
    for file in "$dir"/license* "$dir"/licence* "$dir"/copying* "$dir"/notice* "$dir"/unlicense* "$dir"/copyright*; do
        if [ -e "$file" ]; then
            mkdir -p "$crates/$name-$version"
            cp -R "$file" "$crates/$name-$version/"
            copied=1
        fi
    done
    if [ "$copied" = 0 ]; then
        without+=("$name $version")
    fi
    printf '%s %s | %s | %s\n' "$name" "$version" "$license" "$repository" >>"$crates/INDEX.txt"
    count=$((count + 1))
done <<<"$rows"

if [ "$count" -lt 100 ]; then
    echo "error: only $count crates found, the dependency walk is broken" >&2
    exit 1
fi
{
    echo
    echo "$count crates. The crates below ship no license file of their own; their license is the SPDX expression above:"
    printf "  %s\n" ${without[@]+"${without[@]}"}
} >>"$crates/INDEX.txt"
echo "$count crates, ${#without[@]} without a license file"
