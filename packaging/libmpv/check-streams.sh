#!/usr/bin/env bash
# Usage: packaging/libmpv/check-streams.sh CHECK_LIBMPV
#
# Plays HTTPS files and HLS streams with CHECK_LIBMPV, built from check-libmpv.c against the
# libmpv a package ships, to check its TLS, demuxing and decoding the way Jellyfin serves media.
# Needs python3 for auth-proxy.py, which sits next to this script.
set -euo pipefail

check=$1
here=$(cd "$(dirname "$0")" && pwd)
log=$(mktemp)

for codec in h264 h265; do
    "$check" "https://test-videos.co.uk/vids/bigbuckbunny/mp4/$codec/360/Big_Buck_Bunny_360_10s_1MB.mp4"
done
# HLS over HTTPS, as Jellyfin serves a transcode: TS segments, then fMP4 ones, with a header like the access token.
for stream in bipbop_4x3/bipbop_4x3_variant.m3u8 img_bipbop_adv_example_fmp4/master.m3u8; do
    "$check" "https://devstreaming-cdn.apple.com/videos/streaming/examples/$stream" \
        end=15 "http-header-fields=X-Check: 1"
done
# Jellyfin refuses each playlist and segment request that lacks the Authorization header.
python3 "$here/auth-proxy.py" 8765 https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_4x3/ 2>"$log" &
proxy=$!
trap 'kill "$proxy" 2>/dev/null || true; rm -f "$log"' EXIT
for _ in $(seq 1 60); do
    if grep -qx listening "$log"; then
        break
    fi
    sleep 0.5
done
if ! grep -qx listening "$log"; then
    echo "error: auth-proxy.py did not start" >&2
    cat "$log" >&2
    exit 1
fi
if ! "$check" http://127.0.0.1:8765/bipbop_4x3_variant.m3u8 end=15 "http-header-fields=X-Check: 1"; then
    grep -E '" 401 ' "$log" | head -n 5
    exit 1
fi
grep -c '" 200 ' "$log"
