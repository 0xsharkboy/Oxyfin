#!/usr/bin/env bash
# Generates a test authority and a certificate it signs for localhost.
# The keys only serve the tests: they protect nothing.
set -euo pipefail
cd "$(dirname "$0")"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

key() { openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$work/$1.pem"; }
key ca
key server
openssl req -x509 -new -key "$work/ca.pem" -subj "/CN=Oxyfin test authority" -days 36500 \
    -addext "basicConstraints=critical,CA:TRUE" -addext "keyUsage=critical,keyCertSign,cRLSign" \
    -out "$work/ca.crt"
openssl req -new -key "$work/server.pem" -subj "/CN=localhost" -out "$work/server.csr"
printf '%s\n' "subjectAltName=DNS:localhost,IP:127.0.0.1" "basicConstraints=critical,CA:FALSE" \
    "extendedKeyUsage=serverAuth" > "$work/server.ext"
openssl x509 -req -in "$work/server.csr" -CA "$work/ca.crt" -CAkey "$work/ca.pem" -CAcreateserial \
    -days 36500 -extfile "$work/server.ext" -out "$work/server.crt"

openssl x509 -in "$work/ca.crt" -outform DER -out ca.der
openssl x509 -in "$work/server.crt" -outform DER -out server.der
openssl pkcs8 -topk8 -nocrypt -in "$work/server.pem" -outform DER -out server.key.der
