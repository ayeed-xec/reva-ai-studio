import hmac
import json
import os
import shutil
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

ROOT = os.environ.get("RECEIVE_ROOT", "/data/models")
FOLDER = os.environ["FOLDER"]
TICKET = os.environ["RECEIVE_TICKET"].encode()
STAGING = os.path.join(ROOT, ".incoming-" + FOLDER)
FINAL = os.path.join(ROOT, FOLDER)
IDLE_SECONDS = 6 * 3600
LARGEST_PART = 64 * 1024 * 1024
last_seen = [time.monotonic()]
lock = threading.Lock()


def safe(path):
    parts = path.split("/")
    if not path or len(parts) > 12:
        return None
    for part in parts:
        if not part or part.startswith(".") or "\\" in part or ":" in part or "\0" in part:
            return None
    return os.path.join(STAGING, *parts)


def sizes():
    found = {}
    for top, _, files in os.walk(STAGING):
        for name in files:
            full = os.path.join(top, name)
            found[os.path.relpath(full, STAGING)] = os.path.getsize(full)
    return found


class Receiver(BaseHTTPRequestHandler):
    def answer(self, code, body):
        data = json.dumps(body).encode()
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def allowed(self):
        last_seen[0] = time.monotonic()
        given = self.headers.get("X-Reva-Ticket", "").encode()
        if hmac.compare_digest(given, TICKET):
            return True
        self.answer(403, {"error": "wrong ticket"})
        return False

    def body(self):
        length = int(self.headers.get("Content-Length", "0"))
        if length < 0 or length > LARGEST_PART:
            raise ValueError("part too large")
        return self.rfile.read(length)

    def do_GET(self):
        if not self.allowed():
            return
        if urlparse(self.path).path.endswith("/status"):
            self.answer(200, {"exists": os.path.exists(FINAL), "files": sizes()})
        else:
            self.answer(404, {"error": "unknown"})

    def do_PUT(self):
        if not self.allowed():
            return
        query = parse_qs(urlparse(self.path).query)
        target = safe(query.get("path", [""])[0])
        try:
            offset = int(query.get("offset", ["-1"])[0])
        except ValueError:
            offset = -1
        if target is None or offset < 0 or os.path.exists(FINAL):
            self.answer(400, {"error": "bad request"})
            return
        data = self.body()
        with lock:
            os.makedirs(os.path.dirname(target), exist_ok=True)
            current = os.path.getsize(target) if os.path.exists(target) else 0
            if current != offset:
                self.answer(200, {"accepted": False, "size": current})
                return
            with open(target, "ab") as file:
                file.write(data)
                file.flush()
                os.fsync(file.fileno())
            self.answer(200, {"accepted": True, "size": current + len(data)})

    def do_POST(self):
        if not self.allowed():
            return
        if not urlparse(self.path).path.endswith("/finish"):
            self.answer(404, {"error": "unknown"})
            return
        wanted = json.loads(self.body() or b"{}").get("files", {})
        with lock:
            have = sizes()
            missing = [path for path, size in wanted.items() if have.get(path) != size]
            if missing or os.path.exists(FINAL):
                self.answer(200, {"done": False, "missing": missing[:20], "exists": os.path.exists(FINAL)})
                return
            os.rename(STAGING, FINAL)
        self.answer(200, {"done": True})
        threading.Thread(target=self.server.shutdown, daemon=True).start()

    def log_message(self, format, *args):
        sys.stdout.write("%s\n" % (format % args))
        sys.stdout.flush()


def watch():
    while True:
        time.sleep(60)
        if time.monotonic() - last_seen[0] > IDLE_SECONDS:
            print("No data arrived for six hours; stopping.", flush=True)
            shutil.rmtree(STAGING, ignore_errors=True)
            os._exit(1)


def main():
    os.makedirs(STAGING, exist_ok=True)
    server = ThreadingHTTPServer(("0.0.0.0", int(os.environ.get("RECEIVE_PORT", "8080"))), Receiver)
    threading.Thread(target=watch, daemon=True).start()
    print("Ready to receive %s." % FOLDER, flush=True)
    server.serve_forever()
    print("Received every file into %s." % FINAL, flush=True)


main()
