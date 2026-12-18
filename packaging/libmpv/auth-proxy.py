"""Usage: auth-proxy.py PORT UPSTREAM

Serves UPSTREAM (a URL ending in /) on 127.0.0.1:PORT, but answers 401 to any request without
the X-Check: 1 header, as Jellyfin does without its Authorization header. CI plays an HLS
stream through it to check that every nested request of libmpv carries the user's headers.
Prints "listening" to stderr once it accepts connections.
"""

import http.server
import socketserver
import sys
import urllib.request

PORT = int(sys.argv[1])
UPSTREAM = sys.argv[2]


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.headers.get("X-Check") != "1":
            self.send_error(401, "missing X-Check header")
            return
        with urllib.request.urlopen(UPSTREAM + self.path.lstrip("/")) as response:
            body = response.read()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class Server(http.server.ThreadingHTTPServer):
    # HTTPServer looks up the host name of the address, which can stall for long on macOS runners.
    def server_bind(self):
        socketserver.TCPServer.server_bind(self)
        self.server_name, self.server_port = self.server_address[:2]


server = Server(("127.0.0.1", PORT), Handler)
print("listening", file=sys.stderr, flush=True)
server.serve_forever()
