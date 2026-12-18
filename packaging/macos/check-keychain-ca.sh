#!/usr/bin/env bash
# Usage: packaging/macos/check-keychain-ca.sh CHECK_LIBMPV CA_BUNDLE
#
# In the admin trust settings of this Mac, trusts a root made here for TLS, denies a second and
# trusts a third for S/MIME only. Exports the Keychain with CA_BUNDLE, the ca_bundle example of
# oxyfin-player, checks that the export holds the first root and neither of the others, and
# plays a stream signed by the first root from packaging/libmpv/tls13-server.py with
# CHECK_LIBMPV and the export as its CA file, as Oxyfin does. Needs sudo without a password,
# openssl and a python3 with TLS 1.3.
set -euo pipefail

check=$1
export_tool=$2
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
port=8767
system=/Library/Keychains/System.keychain

# The roots stay trusted: removing admin trust settings waits for an authorization dialog,
# and the runner is discarded after the job.
trap 'kill "${server:-}" 2>/dev/null || true; rm -rf "$work"' EXIT

# bounded SECONDS COMMAND...: runs COMMAND, killed if it runs longer than SECONDS.
bounded() {
    perl -e 'alarm shift; exec @ARGV or die "exec: $!"' "$@"
}

cat >"$work/cert.cnf" <<'EOF'
[req]
distinguished_name = name
prompt = no
[name]
CN = Oxyfin CI
[root]
basicConstraints = critical, CA:true
keyUsage = critical, keyCertSign, cRLSign
[leaf]
subjectAltName = IP:127.0.0.1
EOF
for name in trusted denied smime; do
    openssl req -x509 -newkey rsa:2048 -nodes -days 2 -config "$work/cert.cnf" -extensions root \
        -subj "/CN=Oxyfin CI $name root" -keyout "$work/$name.key" -out "$work/$name.pem" 2>/dev/null
done
openssl req -new -newkey rsa:2048 -nodes -config "$work/cert.cnf" -subj /CN=127.0.0.1 \
    -keyout "$work/leaf.key" -out "$work/leaf.csr" 2>/dev/null
openssl x509 -req -in "$work/leaf.csr" -CA "$work/trusted.pem" -CAkey "$work/trusted.key" \
    -CAcreateserial -days 2 -extfile "$work/cert.cnf" -extensions leaf -out "$work/leaf.pem" 2>/dev/null

bounded 60 sudo -n security add-trusted-cert -d -r trustRoot -p ssl -k "$system" "$work/trusted.pem"
bounded 60 sudo -n security add-trusted-cert -d -r deny -k "$system" "$work/denied.pem"
bounded 60 sudo -n security add-trusted-cert -d -r trustRoot -p smime -k "$system" "$work/smime.pem"

bounded 60 "$export_tool" "$work/bundle.pem"
echo "bundle: $(grep -c 'BEGIN CERTIFICATE' "$work/bundle.pem") certificates"
if ! grep -qxF "$(sed -n 2p "$work/trusted.pem")" "$work/bundle.pem"; then
    echo "error: the export lacks the root trusted for TLS" >&2
    exit 1
fi
for name in denied smime; do
    if grep -qxF "$(sed -n 2p "$work/$name.pem")" "$work/bundle.pem"; then
        echo "error: the export holds the $name root" >&2
        exit 1
    fi
done
echo "the export holds the root trusted for TLS, not the denied one nor the S/MIME one"

mkdir "$work/media"
curl --max-time 60 --fail --silent --show-error --location --retry 5 --retry-all-errors \
    --output "$work/media/segment.ts" \
    https://devstreaming-cdn.apple.com/videos/streaming/examples/bipbop_4x3/gear1/fileSequence0.ts
python3 "$here/../libmpv/tls13-server.py" "$port" "$work/leaf.pem" "$work/leaf.key" "$work/media" 2>"$work/log" &
server=$!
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
bounded 180 "$check" "https://127.0.0.1:$port/segment.ts" tls-verify=yes "tls-ca-file=$work/bundle.pem"
cat "$work/log"
grep -q 'GET /segment.ts HTTP/1.1" 200 TLSv1.3$' "$work/log"
