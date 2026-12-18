"""Usage: tls13-server.py PORT CERT KEY DIRECTORY

Serves DIRECTORY on 127.0.0.1:PORT over HTTPS that accepts TLS 1.3 only, with the certificate
CERT and its key KEY, and logs the TLS version of each request. Prints "listening" to stderr
once it accepts connections. CI plays a file through it to check that libmpv speaks TLS 1.3.
"""

import functools
import http.server
import socketserver
import ssl
import sys

PORT = int(sys.argv[1])
CERT, KEY, DIRECTORY = sys.argv[2:5]

if not ssl.HAS_TLSv1_3:
    sys.exit(f"error: {ssl.OPENSSL_VERSION} of this python3 lacks TLS 1.3")
print(ssl.OPENSSL_VERSION, file=sys.stderr, flush=True)


class Handler(http.server.SimpleHTTPRequestHandler):
    def log_request(self, code="-", size="-"):
        self.log_message('"%s" %s %s', self.requestline, code, self.request.version())


class Server(http.server.ThreadingHTTPServer):
    # HTTPServer looks up the host name of the address, which can stall for long on macOS runners.
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


context = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
context.minimum_version = ssl.TLSVersion.TLSv1_3
context.load_cert_chain(CERT, KEY)
server = Server(("127.0.0.1", PORT), functools.partial(Handler, directory=DIRECTORY))
server.socket = context.wrap_socket(server.socket, server_side=True)
print("listening", file=sys.stderr, flush=True)
server.serve_forever()
