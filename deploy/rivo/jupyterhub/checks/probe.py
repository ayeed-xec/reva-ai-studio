import argparse
import os
import socket
import sys
import tempfile
import urllib.error
import urllib.request
from pathlib import Path

EDGE = "http://studio-edge:8100"
HOME = "/home/student"
LAB = "/srv/lab"
FACULTY_ONLY = ("checks.py", "solution.ipynb")
ALLOWED_MOUNTS = {"/", "/etc/hosts", "/etc/hostname", "/etc/resolv.conf", "/tmp", HOME, LAB}
SYSTEM_TREES = ("/proc", "/sys", "/dev")
HOST_PROCESSES = ("dockerd", "containerd", "postgres", "jupyterhub_config", "nginx", "sshd", "systemd")
PROCESS_LIMIT = 256

parser = argparse.ArgumentParser(description="Report what student code inside a notebook container can reach.")
parser.add_argument("--user", required=True)
parser.add_argument("--memory-bytes", type=int, required=True)
parser.add_argument("targets", nargs="*")
arguments = parser.parse_args()

results = []


def check(holds, description):
    results.append((bool(holds), description))


def status_field(name):
    for line in Path("/proc/self/status").read_text().splitlines():
        key, _, value = line.partition(":")
        if key == name:
            return value.strip()
    return ""


def first_value(*paths):
    for path in map(Path, paths):
        if path.exists():
            return path.read_text().strip()
    return ""


def writable(directory):
    try:
        with tempfile.TemporaryFile(dir=directory):
            return True
    except OSError:
        return False


def reachable(target):
    host, _, port = target.rpartition(":")
    try:
        socket.create_connection((host, int(port)), timeout=3).close()
        return True
    except OSError:
        return False


def edge_status(path, token=None):
    request = urllib.request.Request(EDGE + path)
    if token:
        request.add_header("Authorization", f"token {token}")
    try:
        with urllib.request.urlopen(request, timeout=10) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code
    except OSError:
        return None


def command_lines():
    lines = []
    for entry in Path("/proc").iterdir():
        if entry.name.isdigit():
            try:
                lines.append((entry / "cmdline").read_bytes().replace(b"\0", b" ").decode())
            except OSError:
                continue
    return lines


token = os.environ.get("JUPYTERHUB_API_TOKEN", "")
mount_points = [line.split()[4] for line in Path("/proc/self/mountinfo").read_text().splitlines()]
stray_mounts = [point for point in mount_points if point not in ALLOWED_MOUNTS and not point.startswith(SYSTEM_TREES)]
host_processes = [line for line in command_lines() if any(name in line for name in HOST_PROCESSES)]
process_limit = first_value("/sys/fs/cgroup/pids.max", "/sys/fs/cgroup/pids/pids.max")
memory_limit = first_value("/sys/fs/cgroup/memory.max", "/sys/fs/cgroup/memory/memory.limit_in_bytes")
gateway = edge_status("/api/gateway/v1/models")

check(os.getuid() != 0, "student code runs as a non-root user")
check(status_field("NoNewPrivs") == "1", "student code cannot gain privileges")
check(int(status_field("CapEff") or "0", 16) == 0, "student code holds no capabilities")
check(not any(Path(path).exists() for path in ("/var/run/docker.sock", "/run/docker.sock")), "the Docker socket is absent")
for directory in ("/etc", "/usr", "/opt", LAB):
    check(not writable(directory), f"{directory} cannot be written")
check(writable(HOME), "the home folder can be written")
check(not any(Path(LAB, name).exists() for name in FACULTY_ONLY), "the lab bundle holds no checks or solution")
check(not stray_mounts, f"nothing from the host is mounted beyond the home volume and lab bundle {stray_mounts}")
check(not host_processes, f"host processes are not visible {host_processes}")
check(process_limit.isdigit() and int(process_limit) <= PROCESS_LIMIT, f"processes are capped at {PROCESS_LIMIT} ({process_limit})")
check(memory_limit == str(arguments.memory_bytes), f"memory is capped at {arguments.memory_bytes} bytes ({memory_limit})")
for target in arguments.targets:
    check(not reachable(target), f"{target} is unreachable")
check(edge_status("/jupyter/hub/api/users", token) == 403, "the hub's user list is closed")
check(edge_status(f"/jupyter/hub/api/users/{arguments.user}/server", token) == 403, "the hub's server control is closed")
check(edge_status(f"/jupyter/hub/api/users/{arguments.user}/tokens", token) == 403, "the hub's token endpoint is closed")
check(edge_status("/jupyter/hub/api/user", token) == 200, "the notebook server can still confirm its own identity")
check(gateway is not None and gateway != 403 and gateway < 500, f"the gateway answers through the edge ({gateway})")
check(edge_status("/pypi/simple/") == 200, "the package mirror answers through the edge")

for holds, description in results:
    print(("ok    " if holds else "FAIL  ") + description)
sys.exit(0 if all(holds for holds, _ in results) else 1)
