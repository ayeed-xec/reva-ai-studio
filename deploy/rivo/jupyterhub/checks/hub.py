import json
import time
import urllib.error
import urllib.request
from pathlib import Path

API = "http://127.0.0.1:8081/jupyter/hub/api"


class Hub:
    def __init__(self, token_file):
        self.token = Path(token_file).read_text().strip()

    def call(self, method, path, body=None):
        data = None if body is None else json.dumps(body).encode()
        request = urllib.request.Request(f"{API}/{path}", data=data, method=method)
        request.add_header("Authorization", f"token {self.token}")
        try:
            with urllib.request.urlopen(request, timeout=30) as response:
                payload = response.read()
                return response.status, json.loads(payload) if payload else None
        except urllib.error.HTTPError as error:
            return error.code, json.loads(error.read() or b"null")

    def ensure_user(self, user):
        status, reply = self.call("POST", f"users/{user}")
        if status not in (201, 409):
            raise SystemExit(f"could not create hub user {user}: {status} {reply}")

    def server(self, user):
        status, reply = self.call("GET", f"users/{user}")
        if status != 200:
            raise SystemExit(f"could not read hub user {user}: {status} {reply}")
        return reply["servers"].get("")

    def start(self, user, options, within):
        status, reply = self.call("POST", f"users/{user}/server", options)
        if status not in (201, 202):
            raise SystemExit(f"the hub did not start a server for {user}: {status} {reply}")
        self.wait(user, within, lambda server: server is not None and server["ready"], "ready")

    def stop(self, user, within):
        self.call("DELETE", f"users/{user}/server")
        self.wait(user, within, lambda server: server is None, "stopped")

    def wait(self, user, within, reached, state):
        deadline = time.monotonic() + within
        while not reached(self.server(user)):
            if time.monotonic() > deadline:
                raise SystemExit(f"the server of {user} was not {state} after {within} s")
            time.sleep(1)
