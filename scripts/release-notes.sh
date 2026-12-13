#!/usr/bin/env bash
# Prints the GitHub release notes of a version in Markdown, built from the
# description of its metainfo <release>, the default screenshot pinned to the
# tag and the Download table of the README.
# Usage: release-notes.sh X.Y.Z [METAINFO] [README]
set -euo pipefail

version=${1:?usage: release-notes.sh X.Y.Z [METAINFO] [README]}
metainfo=${2:-data/io.github._0xsharkboy.Oxyfin.metainfo.xml}
readme=${3:-README.md}
tag=v$version

die() {
  echo "error: $*" >&2
  exit 1
}

# One line for the whole file, so that each element matches on a single line.
flat=$(tr '\n' ' ' < "$metainfo" | tr -s '[:space:]' ' ')

release=$(grep -oE "<release version=\"${version//./\\.}\"[^>]*[^/]>.*" <<< "$flat" | sed 's|</release>.*||') ||
  die "no <release version=\"$version\"> with a description in $metainfo"
grep -q '<description>' <<< "$release" || die "the $version release in $metainfo has no description"

markdown=$(sed -E \
  -e 's|.*<description>||' -e 's|</description>.*||' \
  -e 's#</?em>#*#g' -e 's#</?code>#`#g' \
  -e 's# *</(p|ul|li)> *#</\1>#g' \
  -e 's# *<p> *#\n\n#g' -e 's# *<ul> *#\n#g' -e 's# *<li> *#\n- #g' \
  -e 's#</(p|ul|li)>##g' \
  -e 's#&lt;#<#g' -e 's#&gt;#>#g' -e 's#&quot;#"#g' -e "s#&apos;#'#g" -e 's#&amp;#\&#g' \
  <<< "$release" | sed -e '/./,$!d')
if grep -qE '<[a-z/]' <<< "$markdown"; then
  die "the $version release description in $metainfo uses markup other than p, ul, li, em and code"
fi

# The first paragraph opens the notes; the rest of the description follows the downloads.
summary=$(sed '/^$/,$d' <<< "$markdown")
highlights=$(sed '1,/^$/d' <<< "$markdown")

repo=$(grep -oE '<url type="vcs-browser">[^<]*' <<< "$flat" | sed 's/.*>//') || die "no vcs-browser url in $metainfo"
screenshot=$(grep -oE '<screenshot type="default">.*' <<< "$flat" | sed 's|</screenshot>.*||') ||
  die "no default screenshot in $metainfo"
caption=$(grep -oE '<caption>[^<]*' <<< "$screenshot" | head -n 1 | sed 's/.*>//')
image=$(grep -oE '<image[^>]*>[^<]*' <<< "$screenshot" | head -n 1 | sed 's/.*>//')
image=$(sed -E "s#^(https://raw\.githubusercontent\.com/[^/]+/[^/]+/)[^/]+/#\1$tag/#" <<< "$image")

downloads=$(awk '
  /^## / { section = ($0 == "## Download"); next }
  section && /^\|/ { print; table = 1; next }
  table { exit }
' "$readme" | sed "s/VERSION/$version/g")
[[ -n $downloads ]] || die "no table in the Download section of $readme"

cat << EOF
$summary

![$caption]($image)

## Download

$downloads

The packages are not signed: see [Download]($repo/blob/$tag/README.md#download) for the first launch on Windows and macOS. Check a download against \`SHA256SUMS\`. Nix users can also run \`nix run ${repo/#https:\/\/github.com\//github:}/$tag\`.
EOF

if [[ -n ${highlights//[[:space:]]/} ]]; then
  printf '\n## Highlights\n\n%s\n' "$highlights"
fi

cat << EOF

Known limits are listed in [ROADMAP.md]($repo/blob/$tag/ROADMAP.md#known-limits); every change is in [CHANGELOG.md]($repo/blob/$tag/CHANGELOG.md). Found a bug? [Report it]($repo/issues/new/choose).
EOF
