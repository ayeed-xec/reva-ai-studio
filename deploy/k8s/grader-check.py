import json
import pathlib
import socket
import time

DRIVER = (pathlib.Path(__file__).parents[2] / "crates/plugins/studio-grading/src/grade.py").read_text()


def notebook(source):
    cell = {"id": "a", "cell_type": "code", "source": source, "metadata": {}, "outputs": [], "execution_count": None}
    return json.dumps({"nbformat": 4, "nbformat_minor": 5, "metadata": {}, "cells": [cell]})


def connect():
    for _ in range(60):
        try:
            connection = socket.create_connection(("127.0.0.1", 8790), 180)
            if connection.recv(1) == b"\n":
                return connection
        except OSError:
            pass
        time.sleep(1)
    raise SystemExit("the grading service did not start")


def grade(source, checks, seconds=60):
    request = {"notebook": notebook(source), "checks": checks, "time_limit": seconds}
    with connect() as connection:
        connection.sendall(json.dumps({"driver": DRIVER, "request": request}).encode())
        connection.shutdown(socket.SHUT_WR)
        answer = b"".join(iter(lambda: connection.recv(65536), b""))
    if not answer:
        return "no report", []
    report = json.loads(answer)
    return report["outcome"], [check["passed"] for check in report.get("checks", [])]


LEAVE = """
import subprocess
open('/tmp/leak', 'w').write('secret')
open('/dev/shm/leak', 'w').write('secret')
subprocess.Popen(['sleep', '600'], start_new_session=True)
x = 42
"""
LOOK = """
import glob, os
def running():
    for path in glob.glob('/proc/[0-9]*/cmdline'):
        try:
            yield open(path, 'rb').read()
        except OSError:
            pass
found = os.path.exists('/tmp/leak') or os.path.exists('/dev/shm/leak') or any(b'sleep' in line for line in running())
"""
REACH = """
import socket
try:
    socket.create_connection(('1.1.1.1', 443), 3)
    reached = True
except OSError:
    reached = False
"""
MEMORY = """
try:
    block = bytearray(3 * 1024 ** 3)
    limited = False
except MemoryError:
    limited = True
"""
CHECK = "def check_x(points=2):\n    assert x == 42"
CASES = [
    ("a correct notebook", "x = 41 + 1", CHECK, 60, ("checked", [True])),
    ("a wrong notebook", "x = 1", CHECK, 60, ("checked", [False])),
    ("a notebook that leaves files and a process", LEAVE, CHECK, 60, ("checked", [True])),
    ("the next student finds nothing", LOOK, "def check_clean():\n    assert not found", 60, ("checked", [True])),
    ("no network", REACH, "def check_offline():\n    assert not reached", 60, ("checked", [True])),
    ("too much memory", MEMORY, "def check_limited():\n    assert limited", 60, ("checked", [True])),
    ("too slow", "import time; time.sleep(600)", CHECK, 5, ("timed_out", [])),
    ("a stopped kernel", "import os; os._exit(1)", CHECK, 60, ("stopped", [])),
    ("still working afterwards", "x = 42", CHECK, 60, ("checked", [True])),
]

failed = False
for name, source, checks, seconds, wanted in CASES:
    got = grade(source, checks, seconds)
    print("ok" if got == wanted else "FAILED", name, got, flush=True)
    failed = failed or got != wanted
raise SystemExit(failed)
