#!/usr/bin/env bash
# Usage: packaging/licenses/notices.sh LICENSES_DIR
#
# Writes LICENSES_DIR/THIRD-PARTY-NOTICES.txt from the COMPONENT file of each folder of
# LICENSES_DIR (one line: name|version|license|url) and the crates of rust-crates/INDEX.txt.
set -euo pipefail

dir=$1
notices=$dir/THIRD-PARTY-NOTICES.txt

{
    cat <<'TEXT'
Third-party notices of Oxyfin
=============================

Oxyfin is free software under the GNU General Public License version 3 (oxyfin/LICENSE).
It bundles the components below. Their license texts are in the folder named after each one,
next to this file, and the Rust crates linked into the oxyfin binary are in rust-crates/.

Components
----------

TEXT
    for component in "$dir"/*/COMPONENT; do
        IFS='|' read -r name version license url <"$component"
        printf '%s %s\n    License: %s\n    Source: %s\n    Texts: %s/\n\n' "$name" "$version" "$license" "$url" "$(basename "$(dirname "$component")")"
    done
    echo "Rust crates"
    echo "-----------"
    echo
    echo "rust-crates/INDEX.txt lists every crate, with its version, license and repository, and"
    echo "rust-crates/NAME-VERSION/ holds the license files of its sources."
} >"$notices"
test -s "$notices"
