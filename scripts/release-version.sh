#!/usr/bin/env bash
# Checks that a release tag matches the version in Cargo.toml and the newest metainfo release.
# Usage: release-version.sh vX.Y.Z
# Prints X.Y.Z on success; run it from the repository root.
set -euo pipefail

tag=${1:-}
if [[ ! $tag =~ ^v([0-9]+\.[0-9]+\.[0-9]+)$ ]]; then
  echo "error: '$tag' is not a release tag of the form vX.Y.Z" >&2
  exit 1
fi
version=${BASH_REMATCH[1]}

cargo=$(awk '
  /^\[/ { section = $0 }
  section == "[workspace.package]" && /^version *=/ { gsub(/^version *= *"|".*$/, ""); print; exit }
' Cargo.toml)
metainfo=$(grep -oE '<release version="[^"]+"' data/io.github._0xsharkboy.Oxyfin.metainfo.xml |
  head -n 1 | sed -E 's/.*"(.+)"/\1/')

status=0
if [[ $cargo != "$version" ]]; then
  echo "error: tag $tag, but Cargo.toml [workspace.package] has version '$cargo'" >&2
  status=1
fi
if [[ $metainfo != "$version" ]]; then
  echo "error: tag $tag, but the newest <release> in the metainfo is '$metainfo'" >&2
  status=1
fi
if [[ $status -ne 0 ]]; then
  echo "See CONTRIBUTING.md, Releases." >&2
  exit 1
fi
echo "$version"
