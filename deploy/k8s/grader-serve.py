import ctypes
import json
import os
import resource
import shutil
import signal
import socket
import subprocess

PORT = 8790
LONGEST_REQUEST = 64 * 1024 * 1024
START_ALLOWANCE = 50
MEMORY = 2 * 1024 * 1024 * 1024
SCRATCH = ("/tmp", "/dev/shm")
PR_SET_DUMPABLE = 4


def limit_memory():
    resource.setrlimit(resource.RLIMIT_DATA, (MEMORY, MEMORY))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def clean_up():
    if os.getpid() != 1:
        return
    try:
        os.kill(-1, signal.SIGKILL)
    except ProcessLookupError:
        pass
    while True:
        try:
            os.waitpid(-1, 0)
        except ChildProcessError:
            break
    for folder in SCRATCH:
        for entry in os.scandir(folder):
            if entry.is_dir(follow_symlinks=False):
                shutil.rmtree(entry.path, ignore_errors=True)
            else:
                os.unlink(entry.path)


def receive(connection):
    parts = []
    size = 0
    while part := connection.recv(1024 * 1024):
        size += len(part)
        if size > LONGEST_REQUEST:
            raise ValueError("the request is too large")
        parts.append(part)
    return json.loads(b"".join(parts))


def run(message):
    request = message["request"]
    try:
        done = subprocess.run(
            ["python3", "-c", message["driver"]],
            input=json.dumps(request).encode(),
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            timeout=request["time_limit"] + START_ALLOWANCE,
            preexec_fn=limit_memory,
            check=False,
        )
    except subprocess.TimeoutExpired:
        return b'{"outcome": "timed_out", "executed": null}'
    return done.stdout if done.returncode == 0 else b""


def main():
    if os.getpid() == 1:
        ctypes.CDLL(None).prctl(PR_SET_DUMPABLE, 0, 0, 0, 0)
    with socket.create_server(("", PORT), backlog=256) as server:
        while True:
            connection, _ = server.accept()
            with connection:
                connection.settimeout(60)
                try:
                    connection.sendall(b"\n")
                    report = run(receive(connection))
                    clean_up()
                    connection.sendall(report)
                except (OSError, ValueError, KeyError, TypeError) as error:
                    print(f"a grading request failed: {error}", flush=True)
                    clean_up()


main()
