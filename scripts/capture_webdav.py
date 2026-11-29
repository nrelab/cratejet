#!/usr/bin/env python3
"""Sanitized HTTP recording proxy for sccache WebDAV fixture capture (CJ-0002).

Listens on --listen, forwards every request to --backend, and writes one
directory per exchange under --out:

    NN_<METHOD>_<sanitized-path>/
        request.txt    method, path, headers (Authorization redacted)
        request.bin    raw request body (if any)
        response.txt   status line + headers
        response.bin   raw response body (if any)
        meta.json      sizes and sha256 digests

Only metadata and hashes are committed for bodies; request.bin/response.bin
are written for local inspection but bodies are binary artifacts.
"""

import argparse
import hashlib
import http.client
import json
import os
import re
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

HOP_BY_HOP = {
    "connection",
    "keep-alive",
    "proxy-authenticate",
    "proxy-authorization",
    "te",
    "trailers",
    "transfer-encoding",
    "upgrade",
}

SAFE_PATH = re.compile(r"[^A-Za-z0-9._~/-]")


def sha256(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def read_chunked(rfile) -> bytes:
    chunks = []
    while True:
        line = rfile.readline().strip()
        size = int(line.split(b";")[0], 16)
        if size == 0:
            # consume trailers until empty line
            while rfile.readline().strip():
                pass
            break
        chunks.append(rfile.read(size))
        rfile.read(2)  # CRLF
    return b"".join(chunks)


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"
    server_version = "CrateJetFixtureProxy/1.0"

    def log_message(self, fmt, *args):  # quiet
        pass

    def _read_body(self) -> bytes:
        if self.headers.get("Transfer-Encoding", "").lower() == "chunked":
            return read_chunked(self.rfile)
        length = self.headers.get("Content-Length")
        if length:
            return self.rfile.read(int(length))
        return b""

    def _forward_headers(self) -> dict:
        headers = {}
        for key, value in self.headers.items():
            lower = key.lower()
            if lower in HOP_BY_HOP:
                continue
            headers[key] = value
        return headers

    def _read_response_body(self, conn, response) -> bytes:
        if response.getheader("Transfer-Encoding", "").lower() == "chunked":
            # http.client de-chunks when .read() is used on chunked responses
            return response.read()
        length = response.getheader("Content-Length")
        if length is not None:
            return response.read(int(length))
        return response.read()

    def _handle(self):
        body = self._read_body()
        out_headers = self._forward_headers()

        conn = http.client.HTTPConnection(self.server.backend_host, self.server.backend_port, timeout=60)
        try:
            conn.request(self.command, self.path, body=body or None, headers=out_headers)
            response = conn.getresponse()
            resp_body = self._read_response_body(conn, response)
        except Exception as exc:  # noqa: BLE001 - proxy must not die on backend errors
            self.send_error(502, f"backend error: {exc}")
            conn.close()
            return
        finally:
            conn.close()

        # Record the exchange.
        exchange_id = self.server.next_id()
        safe_path = SAFE_PATH.sub("_", self.path)[:120]
        exdir = os.path.join(self.server.out_dir, f"{exchange_id:04d}_{self.command}_{safe_path}")
        os.makedirs(exdir, exist_ok=True)

        req_text = f"{self.command} {self.path} HTTP/1.1\n"
        for key, value in self.headers.items():
            shown = "<redacted>" if key.lower() == "authorization" else value
            req_text += f"{key}: {shown}\n"
        req_text += "\n"
        with open(os.path.join(exdir, "request.txt"), "w") as f:
            f.write(req_text)
        if body:
            with open(os.path.join(exdir, "request.bin"), "wb") as f:
                f.write(body)

        status = f"{response.status} {response.reason}\n"
        for key, value in response.getheaders():
            status += f"{key}: {value}\n"
        status += "\n"
        with open(os.path.join(exdir, "response.txt"), "w") as f:
            f.write(status)
        if resp_body:
            with open(os.path.join(exdir, "response.bin"), "wb") as f:
                f.write(resp_body)

        meta = {
            "exchange": exchange_id,
            "method": self.command,
            "path": self.path,
            "request_body_bytes": len(body),
            "request_body_sha256": sha256(body) if body else None,
            "response_status": response.status,
            "response_body_bytes": len(resp_body),
            "response_body_sha256": sha256(resp_body) if resp_body else None,
        }
        with open(os.path.join(exdir, "meta.json"), "w") as f:
            json.dump(meta, f, indent=2)

        # Relay response to client.
        self.send_response_only(response.status, response.reason)
        for key, value in response.getheaders():
            if key.lower() in HOP_BY_HOP:
                continue
            self.send_header(key, value)
        self.send_header("Content-Length", str(len(resp_body)))
        self.end_headers()
        if resp_body:
            self.wfile.write(resp_body)
        self.wfile.flush()

    do_GET = _handle
    do_HEAD = _handle
    do_PUT = _handle
    do_DELETE = _handle
    do_PROPFIND = _handle
    do_MKCOL = _handle
    do_OPTIONS = _handle
    do_POST = _handle


class ProxyServer(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, addr, backend, out_dir):
        super().__init__(addr, Handler)
        self.backend_host, self.backend_port = backend
        self.out_dir = out_dir
        self._counter_lock = threading.Lock()
        self._counter = 0
        os.makedirs(out_dir, exist_ok=True)

    def next_id(self) -> int:
        with self._counter_lock:
            self._counter += 1
            return self._counter


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--listen", default="127.0.0.1:18081")
    parser.add_argument("--backend", default="127.0.0.1:18080")
    parser.add_argument("--out", required=True)
    args = parser.parse_args()

    listen_host, listen_port = args.listen.rsplit(":", 1)
    backend_host, backend_port = args.backend.rsplit(":", 1)
    server = ProxyServer(
        (listen_host, int(listen_port)),
        (backend_host, int(backend_port)),
        args.out,
    )
    print(f"proxy {args.listen} -> {args.backend}, recording to {args.out}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass
    return 0


if __name__ == "__main__":
    sys.exit(main())
