#!/usr/bin/env bash
# Usage: packaging/libmpv/check-tls13.sh CHECK_LIBMPV
#
# Serves a stream segment with tls13-server.py, which sits next to this script, over HTTPS that
# accepts TLS 1.3 only and a certificate made here, and plays it with CHECK_LIBMPV, built from
# check-libmpv.c. The certificate must be refused until it is passed as the CA, so that
# verification is known to be on. Needs openssl and a python3 with TLS 1.3.
set -euo pipefail

check=$1
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
port=8766
url=https://127.0.0.1:$port/segment.ts

mkdir "$work/media"
curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$work/media/segment.ts" \
    https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_4x3/gear1/fileSequence0.ts
cat >"$work/cert.cnf" <<'EOF'
[req]
distinguished_name = name
x509_extensions = ext
prompt = no
[name]
CN = localhost
[ext]
subjectAltName = DNS:localhost, IP:127.0.0.1
EOF
openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$work/cert.cnf" \
    -keyout "$work/key.pem" -out "$work/cert.pem" 2>/dev/null

python3 "$here/tls13-server.py" "$port" "$work/cert.pem" "$work/key.pem" "$work/media" 2>"$work/log" &
server=$!
trap 'kill "$server" 2>/dev/null || true; rm -rf "$work"' EXIT
for _ in $(seq 1 60); do
    if grep -qx listening "$work/log"; then
        break
    fi
    sleep 0.5
done
if ! grep -qx listening "$work/log"; then
    echo "error: tls13-server.py did not start" >&2
    cat "$work/log" >&2
    exit 1
fi

python3 - "$port" "$work/cert.pem" <<'EOF'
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

if "$check" "$url" tls-verify=yes; then
    echo "error: libmpv played from a server whose certificate it cannot know" >&2
    exit 1
fi
echo "libmpv refuses the unknown certificate"
"$check" "$url" tls-verify=yes "tls-ca-file=$work/cert.pem"
cat "$work/log"
grep -q 'GET /segment.ts HTTP/1.1" 200 TLSv1.3$' "$work/log"
