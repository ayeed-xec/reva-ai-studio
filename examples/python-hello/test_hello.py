import json
import os
import signal
import subprocess
import sys
import time
import unittest
import urllib.error
import urllib.request
from pathlib import Path

HERE = Path(__file__).resolve().parent
HOST = "http://127.0.0.1:8790"


def fetch(path: str, method: str = "GET", body: bytes | None = None) -> tuple[int, bytes]:
    try:
        with urllib.request.urlopen(urllib.request.Request(HOST + path, method=method, data=body), timeout=5) as answer:
            return answer.status, answer.read()
    except urllib.error.HTTPError as error:
        with error:
            return error.code, error.read()


def wait_for_greeting(deadline: float) -> None:
    while time.monotonic() < deadline:
        try:
            if fetch("/api/ext/hellopy/greeting")[0] == 200:
                return
        except OSError:
            pass
        time.sleep(0.2)
    raise AssertionError("The extension did not answer through the fake host within 20 seconds.")


class HelloAgainstFakeHost(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        command = [sys.executable, "-m", "studio_extension.fake_host", "plugin.json", "--", sys.executable, "hello.py"]
        cls.runner = subprocess.Popen(command, cwd=HERE, start_new_session=True)
        wait_for_greeting(time.monotonic() + 20)

    @classmethod
    def tearDownClass(cls):
        os.killpg(cls.runner.pid, signal.SIGTERM)
        cls.runner.wait(timeout=10)

    def test_route_greets_the_signed_in_person(self):
        status, body = fetch("/api/ext/hellopy/greeting")
        self.assertEqual(status, 200)
        self.assertEqual(json.loads(body)["message"], "Hello, Asha Rao")

    def test_page_shows_the_greeting(self):
        status, body = fetch("/api/ext/hellopy/hello")
        self.assertEqual(status, 200)
        self.assertIn(b"<h1>Hello, Asha Rao</h1>", body)

    def test_published_lab_event_is_counted(self):
        before = json.loads(fetch("/api/ext/hellopy/greeting")[1])["labs_published"]
        status, body = fetch("/fake/events/labs.published", "POST", b'{"title": "Tokenisers"}')
        self.assertEqual((status, json.loads(body)["extension_status"]), (200, 200))
        after = json.loads(fetch("/api/ext/hellopy/greeting")[1])["labs_published"]
        self.assertEqual(after, before + 1)


if __name__ == "__main__":
    unittest.main()
