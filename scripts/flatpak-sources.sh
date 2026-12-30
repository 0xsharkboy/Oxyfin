#!/usr/bin/env bash
# Writes flatpak/cargo-sources.json, the crates the offline Flatpak build uses, from Cargo.lock.
# Usage: flatpak-sources.sh
# Run it from the repository root. It needs jq, and fails on a crate that is not from crates.io.
set -euo pipefail

sources=$(jq --raw-input --slurp --indent 4 '
  def field($name): (capture("(^|\n)" + $name + " = \"(?<value>[^\"]+)\"") | .value) // null;
  [split("[[package]]\n")[1:][]
    | {name: field("name"), version: field("version"), source: field("source"), sha: field("checksum")}
    | select(.source)
    | if .source != "registry+https://github.com/rust-lang/crates.io-index" or .sha == null
      then error("\(.name) \(.version) is not a crates.io crate: \(.source)") else . end
    | "cargo/vendor/\(.name)-\(.version)" as $dest
    | {
        type: "archive",
        "archive-type": "tar-gzip",
        url: "https://static.crates.io/crates/\(.name)/\(.name)-\(.version).crate",
        sha256: .sha,
        dest: $dest
      },
      {
        type: "inline",
        contents: "{\"package\": \"\(.sha)\", \"files\": {}}",
        dest: $dest,
        "dest-filename": ".cargo-checksum.json"
      }
  ] + [{
    type: "inline",
    contents: "[source.vendored-sources]\ndirectory = \"cargo/vendor\"\n\n[source.crates-io]\nreplace-with = \"vendored-sources\"\n",
    dest: "cargo",
    "dest-filename": "config"
  }]
' Cargo.lock)
printf '%s' "$sources" > flatpak/cargo-sources.json
