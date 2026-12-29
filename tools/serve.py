"""Dev server: web/'s files (no caching, wasm MIME, byte ranges) and the page from SvelteKit's dev server (`npm run dev`
in site/), which serves the page's modules (site/src/app/, the islands) as sources. python tools/serve.py [--port 3020]
Writes its PID to tools/serve.pid (--pid <file>: elsewhere). --cache: the wasm packages (/src/app/pkg*/) cacheable for
an hour (V8 keeps its compiled wasm only for a cacheable response). --log <file>: every request as JSON lines
(appended): "start", a proxied request's upstream answer "up", then "end" / "error" / "abort", with the request id, the
client's port and ms since start, to tell a request never sent (queued in the browser) from one waiting upstream or
sending.

Routes:
  /catalog/...          D:\\bsq-perf\\pcref\\webparity (replay catalog: maps, replays), read-only
  /data/<stem>.<hash>.<ext>  shared/data.json's content-hashed names: web/envs/<stem>.bsenv.gz (<stem>-astc:
                        web/envs-astc/<stem>.bsenv.gz), web/objects.bsobj.gz,
                        web/gameclips.bssfx.gz or an extension module web/ext/<stem>.wasm; <name>.<hash>.onnx.part<N>:
                        web/models/*/<name>.onnx.part<N>; only while its SHA-256 starts with <hash> (else 404: shared/data.json is stale);
                        a file this checkout lacks (the game-derived data is not in the repository) is streamed from
                        cdn.envs.beatleader.com
  /proxy/<host>/<path>  GET / HEAD forwarded to https://<host>/<path> for BeatLeader / BeatSaver hosts, beatmods.com
                        and totalbs.dev only (they send no CORS headers to localhost), Range passed through; no
                        cookies, credentials or bodies.
  / and any path web/ has no file for
                        the page's SvelteKit dev server: started on a free port for this server's lifetime (site/'s
                        packages installed: npm ci in site/), or --page <url>: one already running (npm run dev in
                        site/: http://127.0.0.1:5173)
"""
import argparse
import functools
import glob
import hashlib
import http.client
import http.server
import itertools
import json
import os
import re
import socket
import subprocess
import threading
import time
import urllib.parse
import urllib.request

HERE = os.path.dirname(os.path.abspath(__file__))
WEB = os.path.normpath(os.path.join(HERE, "..", "web"))
SITE = os.path.normpath(os.path.join(HERE, "..", "site"))
CATALOG = os.path.normpath("D:/bsq-perf/pcref/webparity")
FIXTURES = os.path.join(HERE, "fixtures")

PROXY_HOSTS = re.compile(r"^([a-z0-9-]+\.)*(beatleader\.(com|xyz|net|pro)|beatsaver\.com|beatmods\.com|totalbs\.dev)$")
PROXY_PASS_HEADERS = ("Content-Type", "Content-Length", "Content-Range", "Accept-Ranges", "ETag", "Last-Modified")
HOP_BY_HOP = {"connection", "keep-alive", "proxy-connection", "transfer-encoding", "upgrade", "te", "trailer"}
# this server sets its own
PAGE_DROP_HEADERS = HOP_BY_HOP | {"cache-control", "access-control-allow-origin", "date", "server"}
RANGE = re.compile(r"^bytes=(\d*)-(\d*)$")
DATA_NAME = re.compile(r"^([A-Za-z0-9_-]+)\.([0-9a-f]{12})\.(bsenv\.gz|bsobj\.gz|bssfx\.gz|wasm)$")
# the editor's models' parts (tools/model_parts.py); their names may hold dots
MODEL_PART = re.compile(r"^([A-Za-z0-9_.-]+)\.([0-9a-f]{12})\.onnx\.part(\d+)$")
DATA_CDN = "https://cdn.envs.beatleader.com/"

# (path, mtime_ns, size) -> SHA-256 hex
_data_hashes = {}
_data_lock = threading.Lock()
_data_cdn_noted = False


def data_path(name):
    """The web/ path a content-hashed data name stands for, or None (an unknown name)."""
    m = MODEL_PART.match(name)
    if m:
        stem, _, part = m.groups()
        file = f"{stem}.onnx.part{part}"
        found = glob.glob(os.path.join(glob.escape(WEB), "models", "*", glob.escape(file)))
        return found[0] if found else os.path.join(WEB, "models", file)
    m = DATA_NAME.match(name)
    if not m:
        return None
    stem, _, kind = m.groups()
    if kind == "bsenv.gz" and stem.endswith("-astc"):
        return os.path.join(WEB, "envs-astc", stem[: -len("-astc")] + ".bsenv.gz")
    if kind == "bsenv.gz":
        return os.path.join(WEB, "envs", stem + ".bsenv.gz")
    if stem == "objects" and kind == "bsobj.gz":
        return os.path.join(WEB, "objects.bsobj.gz")
    if stem == "gameclips" and kind == "bssfx.gz":
        return os.path.join(WEB, "gameclips.bssfx.gz")
    if kind == "wasm":
        return os.path.join(WEB, "ext", stem + ".wasm")
    return None


def data_file(name):
    """The web/ file a content-hashed data name stands for, or None (unknown name, missing, or the file's hash
    differs)."""
    path = data_path(name)
    if path is None:
        return None
    digest = (MODEL_PART.match(name) or DATA_NAME.match(name)).group(2)
    try:
        st = os.stat(path)
    except OSError:
        return None
    key = (path, st.st_mtime_ns, st.st_size)
    with _data_lock:
        full = _data_hashes.get(key)
    if full is None:
        h = hashlib.sha256()
        with open(path, "rb") as f:
            for chunk in iter(lambda: f.read(1 << 20), b""):
                h.update(chunk)
        full = h.hexdigest()
        with _data_lock:
            _data_hashes[key] = full
    if not full.startswith(digest):
        print(f"/data/{name}: {path} hashes to {full[:12]} (shared/data.json is stale: run python tools/data_manifest.py)",
              flush=True)
        return None
    return path


# kept-alive upstream connections per host: a TLS handshake per request would dominate the load timings
_pool = {}
_pool_lock = threading.Lock()


def upstream(method, url, headers, redirects=5):
    """Sends one request upstream (following redirects to proxied hosts); returns (connection, response)."""
    for _ in range(redirects + 1):
        u = urllib.parse.urlsplit(url)
        path = u.path + ("?" + u.query if u.query else "")
        for attempt in range(2):
            with _pool_lock:
                idle = _pool.get(u.hostname, [])
                conn = idle.pop() if idle and attempt == 0 else None
            if conn is None:
                conn = http.client.HTTPSConnection(u.hostname, u.port or 443, timeout=30)
            try:
                conn.request(method, path, headers=headers)
                response = conn.getresponse()
                break
            except (http.client.HTTPException, OSError):
                conn.close()
                if attempt == 1:
                    raise
        if response.status in (301, 302, 303, 307, 308) and response.getheader("Location"):
            location = urllib.parse.urljoin(url, response.getheader("Location"))
            response.read()
            release(conn, response, True)
            if not PROXY_HOSTS.match(urllib.parse.urlsplit(location).hostname or ""):
                raise ValueError(f"redirect to a host not proxied: {location}")
            url = location
            continue
        return conn, response
    raise ValueError("too many redirects")


_log_file = None
_log_lock = threading.Lock()
_log_ids = itertools.count(1)
_t0 = time.perf_counter()


def log_event(**fields):
    if _log_file is None:
        return
    fields["t"] = round((time.perf_counter() - _t0) * 1000, 1)
    line = json.dumps(fields, separators=(",", ":"))
    with _log_lock:
        _log_file.write(line + "\n")
        _log_file.flush()


def start_page_server():
    """site/'s dev server on a free port, stopping when this process ends; None when site/'s packages are missing."""
    vite = os.path.join(SITE, "node_modules", "vite", "bin", "vite.js")
    if not os.path.exists(vite):
        print("the page needs site/'s packages: npm ci in site/", flush=True)
        return None
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    subprocess.Popen(
        ["node", vite, "dev", "--port", str(port)],
        cwd=SITE,
        env={**os.environ, "BSR_PARENT_PID": str(os.getpid())},
        creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
    )
    return f"http://127.0.0.1:{port}"


def release(conn, response, complete):
    """Returns a connection whose response was read to its end to the pool; closes it otherwise."""
    if complete and not response.will_close:
        with _pool_lock:
            _pool.setdefault(conn.host, []).append(conn)
    else:
        conn.close()


class Handler(http.server.SimpleHTTPRequestHandler):
    extensions_map = {
        **http.server.SimpleHTTPRequestHandler.extensions_map,
        ".wasm": "application/wasm",
        ".js": "text/javascript",
        ".mjs": "text/javascript",
        ".json": "application/json",
        ".bsenv": "application/octet-stream",
        ".bsor": "application/octet-stream",
        ".dat": "application/json",
    }

    def translate_path(self, path):
        fixture_path = urllib.parse.urlsplit(path).path
        if fixture_path.startswith("/fixtures/"):
            relative = urllib.request.url2pathname(fixture_path[len("/fixtures/"):])
            full = os.path.abspath(os.path.join(FIXTURES, relative))
            if os.path.commonpath([os.path.abspath(FIXTURES), full]) == os.path.abspath(FIXTURES):
                return full
            return os.path.join(FIXTURES, "not-found")
        p = path.split("?", 1)[0]
        if p.startswith("/catalog/"):
            rel = urllib.request.url2pathname(p[len("/catalog/"):])
            full = os.path.normpath(os.path.join(CATALOG, rel))
            if full.startswith(CATALOG):
                return full
        if p.startswith("/data/"):
            # missing or stale: a nonexistent path (404)
            return data_file(p[len("/data/"):]) or os.path.join(WEB, "data", "missing")
        return super().translate_path(path)

    cache_pkg = False

    def end_headers(self):
        cacheable = self.cache_pkg and self.path.split("?", 1)[0].startswith("/src/app/pkg")
        self.send_header("Cache-Control", "max-age=3600" if cacheable else "no-store")
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Expose-Headers", "Content-Range, Content-Length")
        super().end_headers()

    def send_head(self):
        self._range = None
        header = self.headers.get("Range")
        path = self.translate_path(self.path)
        if not header or os.path.isdir(path) or not os.path.isfile(path):
            return super().send_head()
        m = RANGE.match(header.strip())
        size = os.path.getsize(path)
        if not m or (not m.group(1) and not m.group(2)):
            return super().send_head()
        if m.group(1):
            start = int(m.group(1))
            end = min(int(m.group(2)), size - 1) if m.group(2) else size - 1
        else:
            start = max(0, size - int(m.group(2)))
            end = size - 1
        if start >= size or end < start:
            self.send_response(416)
            self.send_header("Content-Range", f"bytes */{size}")
            self.send_header("Content-Length", "0")
            self.end_headers()
            return None
        f = open(path, "rb")
        f.seek(start)
        self._range = end - start + 1
        self.send_response(206)
        self.send_header("Content-Type", self.guess_type(path))
        self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.send_header("Content-Length", str(self._range))
        self.send_header("Accept-Ranges", "bytes")
        self.end_headers()
        return f

    def copyfile(self, source, outputfile):
        n = getattr(self, "_range", None)
        if n is None:
            n = float("inf")
        while n > 0:
            chunk = source.read(int(min(64 * 1024, n)))
            if not chunk:
                break
            outputfile.write(chunk)
            self._sent += len(chunk)
            n -= len(chunk)

    def send_response(self, code, message=None):
        self._status = code
        super().send_response(code, message)

    def logged(self, method, run):
        self._sent = 0
        self._status = None
        rid = next(_log_ids)
        start = time.perf_counter()
        log_event(ev="start", id=rid, m=method, p=self.path[:200], r=self.headers.get("Range"), port=self.client_address[1])
        self._rid = rid
        try:
            run()
        except Exception as e:
            log_event(ev="error", id=rid, st=self._status, b=self._sent, ms=round((time.perf_counter() - start) * 1000, 1), err=repr(e)[:200])
            raise
        log_event(ev="end", id=rid, st=self._status, b=self._sent, ms=round((time.perf_counter() - start) * 1000, 1))

    def proxy_target(self):
        if not self.path.startswith("/proxy/"):
            return None
        rest = self.path[len("/proxy/"):]
        host, _, tail = rest.partition("/")
        host = host.lower()
        if not PROXY_HOSTS.match(host):
            return False
        return f"https://{host}/{tail}"

    def do_GET(self):
        self.logged("GET", lambda: self.serve(head=False))

    def do_HEAD(self):
        self.logged("HEAD", lambda: self.serve(head=True))

    def data_fallback(self):
        """BeatLeader's CDN copy of a data file this checkout lacks, or None."""
        global _data_cdn_noted
        p = self.path.split("?", 1)[0]
        if not p.startswith("/data/"):
            return None
        name = p[len("/data/"):]
        path = data_path(name)
        if path is None or os.path.exists(path):
            return None
        if not _data_cdn_noted:
            _data_cdn_noted = True
            print(f"/data/: {os.path.relpath(path, WEB)} is not here: missing game data comes from {DATA_CDN}", flush=True)
        return DATA_CDN + name

    page_server = None
    # a dev server this process started gets this long to come up
    page_server_until = 0.0

    def for_page(self):
        p = urllib.parse.urlsplit(self.path).path
        if p == "/":
            return True
        if p.startswith(("/data/", "/catalog/", "/fixtures/", "/proxy/")):
            return False
        return not os.path.exists(self.translate_path(self.path))

    def serve(self, head):
        target = self.proxy_target()
        if target is None:
            target = self.data_fallback()
        if target is not None:
            self.proxy(target, head=head)
        elif self.for_page():
            self.forward_to_page(head)
        else:
            super().do_HEAD() if head else super().do_GET()

    def forward_to_page(self, head):
        if self.page_server is None:
            self.send_error(502, "the page needs site/'s packages: npm ci in site/")
            return
        u = urllib.parse.urlsplit(self.page_server)
        # Host kept: the page's links name this server
        headers = {k: v for k, v in self.headers.items() if k.lower() not in HOP_BY_HOP}
        asked = time.perf_counter()
        while True:
            conn = http.client.HTTPConnection(u.hostname, u.port or 80, timeout=60)
            try:
                conn.request("HEAD" if head else "GET", self.path, headers=headers)
                response = conn.getresponse()
                break
            except ConnectionRefusedError as e:
                conn.close()
                if time.monotonic() < self.page_server_until:
                    time.sleep(0.25)
                    continue
                error = e
            except OSError as e:
                conn.close()
                error = e
            log_event(ev="up", id=self._rid, err=repr(error)[:200], ms=round((time.perf_counter() - asked) * 1000, 1))
            self.send_error(502, f"the page's server {self.page_server} does not answer")
            return
        log_event(ev="up", id=self._rid, st=response.status, ms=round((time.perf_counter() - asked) * 1000, 1), len=response.getheader("Content-Length"))
        self.send_response(response.status)
        for name, value in response.getheaders():
            if name.lower() not in PAGE_DROP_HEADERS:
                self.send_header(name, value)
        self.end_headers()
        try:
            while not head and (chunk := response.read1(64 * 1024)):
                self.wfile.write(chunk)
                self._sent += len(chunk)
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError) as e:
            log_event(ev="abort", id=self._rid, b=self._sent, err=type(e).__name__)
        finally:
            conn.close()

    def proxy(self, target, head):
        if target is False:
            self.send_error(403, "host not proxied")
            return
        headers = {"User-Agent": "BeatSaber-Rust-Replays dev proxy", "Accept": self.headers.get("Accept", "*/*")}
        if self.headers.get("Range"):
            headers["Range"] = self.headers["Range"]
        asked = time.perf_counter()
        try:
            conn, response = upstream("HEAD" if head else "GET", target, headers)
        except Exception as e:
            log_event(ev="up", id=self._rid, err=repr(e)[:200], ms=round((time.perf_counter() - asked) * 1000, 1))
            self.send_error(502, f"proxy: {e}")
            return
        log_event(ev="up", id=self._rid, st=response.status, ms=round((time.perf_counter() - asked) * 1000, 1), len=response.getheader("Content-Length"))
        self.send_response(response.status)
        for name in PROXY_PASS_HEADERS:
            value = response.getheader(name)
            if value is not None:
                self.send_header(name, value)
        self.end_headers()
        complete = head
        try:
            if head:
                response.read()
            else:
                # streamed: the page reads replay frames and songs while they download
                while True:
                    chunk = response.read1(64 * 1024)
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    self.wfile.flush()
                    self._sent += len(chunk)
                complete = True
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError) as e:
            # the page dropped the request (an aborted fetch, a media element seeking elsewhere)
            log_event(ev="abort", id=self._rid, b=self._sent, err=type(e).__name__)
        finally:
            release(conn, response, complete)

    def do_PUT(self):
        self.send_error(405)

    def do_POST(self):
        self.send_error(405)

    def do_DELETE(self):
        self.send_error(405)

    def log_request(self, code="-", size="-"):
        # failures only: a page's stray 404s stand out
        if str(code)[:1] in "45":
            super().log_request(code, size)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--port", type=int, default=3020)
    ap.add_argument("--pid", default=os.path.join(HERE, "serve.pid"))
    ap.add_argument("--cache", action="store_true")
    ap.add_argument("--log", default=None)
    ap.add_argument("--page", default=None)
    a = ap.parse_args()
    Handler.cache_pkg = a.cache
    if a.page:
        Handler.page_server = a.page
    else:
        Handler.page_server = start_page_server()
        Handler.page_server_until = time.monotonic() + 60
    if a.log:
        _log_file = open(a.log, "a", encoding="utf-8")
    open(a.pid, "w").write(str(os.getpid()))
    # socketserver's default backlog of 5 refuses some of the page's ~20 simultaneous module requests on Windows
    http.server.ThreadingHTTPServer.request_queue_size = 128
    srv = http.server.ThreadingHTTPServer(("127.0.0.1", a.port), functools.partial(Handler, directory=WEB))
    srv.daemon_threads = True
    print(f"serving {WEB} on http://127.0.0.1:{a.port}/", flush=True)
    srv.serve_forever()
