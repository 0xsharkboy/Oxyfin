#!/usr/bin/env bash
# Builds libmpv, FFmpeg and their dependencies for each architecture given (arm64, x86_64) with
# the scripts of mpv-android, from the sources pinned in sources.txt.
# Usage: build-libmpv.sh ARCH...   (inside `nix develop .#android`)
# The libraries land in build/libmpv/mpv-android/buildscripts/prefix/ARCH/lib.
# JOBS sets how many compilers run at once (4 by default).
set -euo pipefail

here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ndk=${ANDROID_NDK_HOME:?set ANDROID_NDK_HOME to NDK r30}
[ $# -gt 0 ] || { sed -n '2,6p' "${BASH_SOURCE[0]}" | sed 's/^# //' >&2; exit 1; }
export cores=${JOBS:-4}
work=$here/build/libmpv
archives=$work/archives
scripts=$work/mpv-android/buildscripts
mkdir -p "$archives"

# fetch_git DIR COMMIT URL
fetch_git() {
  if [ ! -d "$1/.git" ]; then
    git init -q "$1"
    git -C "$1" remote add origin "$3"
  fi
  if [ "$(git -C "$1" rev-parse -q --verify HEAD || true)" != "$2" ]; then
    git -C "$1" fetch -q --depth 1 origin "$2"
    git -C "$1" -c advice.detachedHead=false checkout -q "$2"
  fi
  git -C "$1" submodule --quiet update --init --recursive --depth 1
}

# fetch_archive DIR SHA256 URL
fetch_archive() {
  local file=$archives/${3##*/}
  [ -f "$file" ] || { curl -sfL --retry 3 "$3" -o "$file.partial" && mv "$file.partial" "$file"; }
  if ! echo "$2  $file" | sha256sum --check --status; then
    echo "$file does not match its checksum in sources.txt" >&2
    return 1
  fi
  # Names the archive unpacked there, so another version replaces it.
  if [ "$(cat "$1/.unpacked" 2>/dev/null || true)" != "$2" ]; then
    rm -rf "$1"
    mkdir -p "$1"
    tar -xf "$file" -C "$1" --strip-components=1
    echo "$2" >"$1/.unpacked"
  fi
}

read -r _ _ commit url < <(grep '^git mpv-android ' "$here/sources.txt")
fetch_git "$work/mpv-android" "$commit" "$url"
mkdir -p "$scripts/deps" "$scripts/sdk"
pids=()
while read -r kind name pin url; do
  case $kind in
    git) [ "$name" = mpv-android ] || { fetch_git "$scripts/deps/$name" "$pin" "$url" & pids+=($!); } ;;
    archive) fetch_archive "$scripts/deps/$name" "$pin" "$url" & pids+=($!) ;;
  esac
done < <(grep -E '^(git|archive) ' "$here/sources.txt")
for pid in "${pids[@]}"; do wait "$pid"; done

# Some systems, such as NixOS, have no /bin/bash.
sed -i '1s|^#!/bin/bash|#!/usr/bin/env -S bash|' "$scripts"/*.sh "$scripts"/include/*.sh "$scripts"/scripts/*.sh
v_ndk=$(sed -n 's/^v_ndk=//p' "$scripts/include/depinfo.sh")
ln -sfn "$ndk" "$scripts/sdk/android-ndk-$v_ndk"
for arch in "$@"; do
  (cd "$scripts" && ./buildall.sh --arch "$arch" mpv)
done
