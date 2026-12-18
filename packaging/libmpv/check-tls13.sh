#!/usr/bin/env bash
# Usage: packaging/libmpv/check-tls13.sh CHECK_LIBMPV
#
# Serves a stream segment with tls13-server.py, which sits next to this script, over HTTPS that
# accepts TLS 1.3 only and a certificate made here, and plays it with CHECK_LIBMPV, built from
# check-libmpv.c. The certificate must be refused until it is passed as the CA, and a certificate
# for another host name must be refused even then, so that verification is known to be on.
# Needs openssl, perl and a python3 with TLS 1.3.
set -euo pipefail

check=$1
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
servers=()
trap 'kill ${servers[@]+"${servers[@]}"} 2>/dev/null || true; rm -rf "$work"' EXIT

# bounded SECONDS COMMAND...: runs COMMAND, killed if it runs longer than SECONDS.
bounded() {
    perl -e 'alarm shift; exec @ARGV or die "exec: $!"' "$@"
}

# serve NAME PORT SAN: serves the segment on PORT with a self-signed certificate NAME for SAN.
serve() {
    local name=$1 port=$2 san=$3
    printf '[req]\ndistinguished_name = name\nx509_extensions = ext\nprompt = no\n[name]\nCN = %s\n[ext]\nsubjectAltName = %s\n' \
        "$name" "$san" >"$work/$name.cnf"
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$work/$name.cnf" \
        -keyout "$work/$name.key" -out "$work/$name.pem" 2>/dev/null
    python3 "$here/tls13-server.py" "$port" "$work/$name.pem" "$work/$name.key" "$work/media" 2>"$work/$name.log" &
    servers+=("$!")
    for _ in $(seq 1 60); do
        if grep -qx listening "$work/$name.log"; then
            return
        fi
        sleep 0.5
    done
    echo "error: tls13-server.py did not start" >&2
    cat "$work/$name.log" >&2
    exit 1
}

mkdir "$work/media"
curl --max-time 60 --fail --silent --show-error --location --retry 5 --retry-all-errors \
    --output "$work/media/segment.ts" \
    https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_4x3/gear1/fileSequence0.ts
serve local 8766 'DNS:localhost, IP:127.0.0.1'
serve other 8768 'DNS:other.invalid'
url=https://127.0.0.1:8766/segment.ts

bounded 60 python3 - 8766 "$work/local.pem" <<'EOF'
import socket, ssl, sys
context = ssl.create_default_context(cafile=sys.argv[2])
context.maximum_version = ssl.TLSVersion.TLSv1_2
try:
    with socket.create_connection(("127.0.0.1", int(sys.argv[1]))) as sock:
        context.wrap_socket(sock, server_hostname="127.0.0.1").close()
except ssl.SSLError as error:
    print(f"the server refuses TLS 1.2: {error.reason}")
    sys.exit(0 if "PROTOCOL" in str(error.reason) else 1)
sys.exit("error: the server accepts TLS 1.2")
EOF

if bounded 180 "$check" "$url" tls-verify=yes; then
    echo "error: libmpv played from a server whose certificate it cannot know" >&2
    exit 1
fi
echo "libmpv refuses the unknown certificate"
if bounded 180 "$check" https://127.0.0.1:8768/segment.ts tls-verify=yes "tls-ca-file=$work/other.pem"; then
    echo "error: libmpv played from a server whose certificate names another host" >&2
    exit 1
fi
echo "libmpv refuses a certificate for another host name"
bounded 180 "$check" "$url" tls-verify=yes "tls-ca-file=$work/local.pem"
cat "$work/local.log"
grep -q 'GET /segment.ts HTTP/1.1" 200 TLSv1.3$' "$work/local.log"
