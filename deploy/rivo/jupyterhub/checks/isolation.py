import argparse
import json
import subprocess
import sys
from pathlib import Path

from hub import Hub

NETWORK = "reva-notebooks"
HOME = "/home/student"
LAB = "/srv/lab"
MEMORY_MIB = 512
LOOPBACK_PORTS = (8000, 8001, 8081)
PROBED_PORTS = (22, 80, 443, 2375, 2376, 5432, 8000, 8001, 8080, 8081)
OUTSIDE = ("pypi.org:443",)
LOOPBACK = {"0100007F", "00000000000000000000000001000000"}
PROBE = Path(__file__).with_name("probe.py")


def docker(*arguments):
    return subprocess.run(["docker", *arguments], check=True, capture_output=True, text=True).stdout


def listeners(port):
    addresses = []
    for table in (Path("/proc/net/tcp"), Path("/proc/net/tcp6")):
        if not table.exists():
            continue
        for line in table.read_text().splitlines()[1:]:
            fields = line.split()
            address, _, local_port = fields[1].rpartition(":")
            if fields[3] == "0A" and int(local_port, 16) == port:
                addresses.append(address)
    return addresses


def container_of(user):
    found = docker("ps", "--quiet", "--no-trunc", "--filter", f"name=^jupyter-{user}$").split()
    if len(found) != 1:
        raise SystemExit(f"expected one running container for {user}, found {len(found)}")
    return json.loads(docker("inspect", found[0]))[0]


def addresses_beyond(container):
    running = docker("ps", "--quiet", "--no-trunc").split()
    others = [record for record in json.loads(docker("inspect", *running)) if record["Id"] != container["Id"]]
    hosts = subprocess.run(["hostname", "-I"], check=True, capture_output=True, text=True).stdout.split()
    gateway = docker("network", "inspect", NETWORK, "--format", "{{(index .IPAM.Config 0).Gateway}}").strip()
    containers = [
        network["IPAddress"]
        for record in others
        for network in record["NetworkSettings"]["Networks"].values()
        if network["IPAddress"]
    ]
    return sorted(set(hosts + containers + [gateway]))


def settings_findings(container):
    host = container["HostConfig"]
    mounts = container["Mounts"]
    expected_mounts = all(
        (mount["Type"] == "volume" and mount["Destination"] == HOME)
        or (mount["Type"] == "bind" and mount["Destination"] == LAB and not mount["RW"])
        for mount in mounts
    )
    return [
        (host["ReadonlyRootfs"], "the root filesystem is read-only"),
        (not host["Privileged"], "the container is not privileged"),
        ("ALL" in (host["CapDrop"] or []), "every capability is dropped"),
        ("no-new-privileges" in (host["SecurityOpt"] or []), "no-new-privileges is set"),
        (0 < (host["PidsLimit"] or 0) <= 256, f"the process count is limited ({host['PidsLimit']})"),
        (host["Memory"] == MEMORY_MIB * 1024 * 1024, f"memory is limited to {MEMORY_MIB} MiB"),
        (host["MemorySwap"] == host["Memory"], "the container cannot swap past its memory limit"),
        ((host["CpuQuota"] or host["NanoCpus"] or 0) > 0, "CPU is limited"),
        (list(container["NetworkSettings"]["Networks"]) == [NETWORK], f"the container joins only {NETWORK}"),
        (container["Config"]["User"] not in ("", "0", "root"), "the container runs as a non-root user"),
        (expected_mounts, "only the home volume and the read-only lab bundle are mounted"),
    ]


parser = argparse.ArgumentParser(description="Prove that a student's notebook container is isolated on this host.")
parser.add_argument("--token-file", required=True)
parser.add_argument("--bundle", required=True)
parser.add_argument("--user", default="isolationprobe")
arguments = parser.parse_args()

hub = Hub(arguments.token_file)
findings = [
    (bool(listeners(port)) and set(listeners(port)) <= LOOPBACK, f"port {port} listens on loopback only")
    for port in LOOPBACK_PORTS
]
hub.ensure_user(arguments.user)
hub.start(arguments.user, {"memory_mib": MEMORY_MIB, "bundle": arguments.bundle}, within=180)
try:
    container = container_of(arguments.user)
    findings += settings_findings(container)
    for holds, description in findings:
        print(("ok    " if holds else "FAIL  ") + description)
    targets = [f"{address}:{port}" for address in addresses_beyond(container) for port in PROBED_PORTS]
    probe = subprocess.run(
        [
            "docker", "exec", "--interactive", container["Id"], "python3", "-",
            "--user", arguments.user,
            "--memory-bytes", str(MEMORY_MIB * 1024 * 1024),
            *targets, *OUTSIDE,
        ],
        input=PROBE.read_text(),
        text=True,
    )
finally:
    hub.stop(arguments.user, within=120)
sys.exit(0 if probe.returncode == 0 and all(holds for holds, _ in findings) else 1)
