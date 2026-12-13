#!/usr/bin/env bash
# Prints the CHANGELOG.md section of a version, without its heading.
# Usage: release-notes.sh X.Y.Z [CHANGELOG]
set -euo pipefail

version=${1:?usage: release-notes.sh X.Y.Z [CHANGELOG]}
changelog=${2:-CHANGELOG.md}

notes=$(awk -v heading="## $version" '
  /^## / { if (found) exit; found = ($0 == heading || index($0, heading " ") == 1); next }
  found { print }
' "$changelog" | sed -e '/./,$!d')

if [[ -z ${notes//[[:space:]]/} ]]; then
  echo "error: no section for $version in $changelog; run git cliff --tag v$version -o CHANGELOG.md" >&2
  exit 1
fi
printf '%s\n' "$notes"
