import asyncio
import hashlib
import os
import shutil
import sys
import tempfile
import zipfile
from pathlib import Path

import docker
from tornado import web

NETWORK = "reva-notebooks"
IMAGE = "reva-notebook:1"
HOME = "/home/student"
LAB_MOUNT = "/srv/lab"
FACULTY_ONLY = frozenset({"checks.py", "solution.ipynb"})
DATASET_MOUNT = f"{HOME}/datasets"
DATASET_LIMIT = 32
SLUG_LIMIT = 63
SLUG_CHARACTERS = frozenset("abcdefghijklmnopqrstuvwxyz0123456789-")
EDGE_NAME = "studio-edge"
EDGE_PORT = 8100
MIB = 1024 * 1024
DEFAULT_MEMORY_MIB = 1024
MIN_MEMORY_MIB = 256
MAX_MEMORY_MIB = 4096
CPU_LIMIT = 1.0
PROCESS_LIMIT = 256
TMP_SIZE = "256m"
BUNDLE_LIMIT_BYTES = 512 * MIB
KEY_LIMIT = 512
KEY_CHARACTERS = frozenset("abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._-")
CULL_EVERY_SECONDS = 30

state_dir = Path(os.environ["STATE_DIRECTORY"])
blob_root = Path(os.environ["STUDIO_BLOB_ROOT"]).resolve()
bundle_cache = state_dir / "bundles"
service_token = Path(os.environ["STUDIO_HUB_SERVICE_TOKEN_FILE"]).read_text().strip()
idle_timeout = int(os.environ["STUDIO_HUB_IDLE_TIMEOUT_SECONDS"])
dataset_root = Path(os.environ["STUDIO_DATASET_ROOT"]).resolve() if os.environ.get("STUDIO_DATASET_ROOT") else None
edge_address = docker.from_env().networks.get(NETWORK).attrs["IPAM"]["Config"][0]["Gateway"]


def refuse(reason):
    return web.HTTPError(400, reason, reason=reason)


def requested_memory(options):
    memory = options.get("memory_mib", DEFAULT_MEMORY_MIB)
    if type(memory) is not int or not MIN_MEMORY_MIB <= memory <= MAX_MEMORY_MIB:
        raise refuse(f"memory_mib must be a whole number from {MIN_MEMORY_MIB} to {MAX_MEMORY_MIB}, not {memory!r}")
    return memory


def bundle_parts(key):
    if not isinstance(key, str) or len(key) > KEY_LIMIT:
        raise refuse(f"bundle {key!r} is not a file key")
    parts = key.split("/")
    if not all(part not in {"", ".", ".."} and set(part) <= KEY_CHARACTERS for part in parts):
        raise refuse(f"bundle {key!r} is not a file key")
    return parts


def folder_signature(folder):
    entries = sorted(
        (str(path.relative_to(folder)), path.stat().st_size, path.stat().st_mtime_ns)
        for path in folder.rglob("*")
        if path.is_file()
    )
    return repr(entries)


def unpacked_bundle(key, parts):
    archive = blob_root.joinpath(*parts)
    if archive.is_dir():
        signature = folder_signature(archive)
    elif archive.is_file():
        signature = ""
    else:
        raise refuse(f"bundle {key} is not in the file store")
    target = bundle_cache / hashlib.sha256(f"{key}\n{signature}".encode()).hexdigest()
    if target.is_dir():
        return target
    bundle_cache.mkdir(mode=0o755, exist_ok=True)
    staging = Path(tempfile.mkdtemp(dir=bundle_cache))
    try:
        if archive.is_dir():
            shutil.rmtree(staging)
            shutil.copytree(
                archive,
                staging,
                ignore=lambda directory, names: [name for name in names if name in FACULTY_ONLY]
                if Path(directory) == archive
                else [],
            )
        else:
            with zipfile.ZipFile(archive) as bundle:
                members = [member for member in bundle.infolist() if member.filename not in FACULTY_ONLY]
                if sum(member.file_size for member in members) > BUNDLE_LIMIT_BYTES:
                    raise refuse(f"bundle {key} unpacks to more than {BUNDLE_LIMIT_BYTES // MIB} MiB")
                bundle.extractall(staging, members=members)
        staging.chmod(0o755)
        staging.rename(target)
    except zipfile.BadZipFile as error:
        raise refuse(f"bundle {key} is not a zip archive") from error
    except OSError:
        if not target.is_dir():
            raise
    finally:
        shutil.rmtree(staging, ignore_errors=True)
    return target


def dataset_slug(slug):
    if not isinstance(slug, str) or not 0 < len(slug) <= SLUG_LIMIT or slug[0] == "-" or not set(slug) <= SLUG_CHARACTERS:
        raise refuse(f"dataset {slug!r} is not a dataset name")
    return slug


def dataset_volumes(entries):
    if not isinstance(entries, list) or len(entries) > DATASET_LIMIT:
        raise refuse(f"datasets must be a list of at most {DATASET_LIMIT} datasets")
    if entries and dataset_root is None:
        raise refuse("datasets were asked for, but STUDIO_DATASET_ROOT is not set for the hub")
    volumes = {}
    for entry in entries:
        if not isinstance(entry, dict):
            raise refuse("each dataset must name its slug and folder")
        slug = dataset_slug(entry.get("slug"))
        parts = bundle_parts(entry.get("folder"))
        directory = dataset_root.joinpath(*parts)
        if not directory.is_dir():
            raise refuse(f"dataset {slug} is not in the dataset folder")
        volumes[str(directory)] = {"bind": f"{DATASET_MOUNT}/{slug}", "mode": "ro"}
    return volumes


async def apply_lab_options(spawner, options):
    spawner.mem_limit = requested_memory(options) * MIB
    volumes = {"reva-home-{username}": HOME}
    environment = {}
    if "bundle" in options:
        parts = bundle_parts(options["bundle"])
        directory = await asyncio.to_thread(unpacked_bundle, options["bundle"], parts)
        volumes[str(directory)] = {"bind": LAB_MOUNT, "mode": "ro"}
        environment["STUDIO_LAB_PATH"] = "/".join(parts[:-1]) or "lab"
    volumes.update(dataset_volumes(options.get("datasets", [])))
    spawner.volumes = volumes
    spawner.environment = environment


def host_config(spawner):
    return {
        "read_only": True,
        "tmpfs": {"/tmp": f"rw,nosuid,nodev,size={TMP_SIZE}"},
        "pids_limit": PROCESS_LIMIT,
        "memswap_limit": spawner.mem_limit,
        "cap_drop": ["ALL"],
        "security_opt": ["no-new-privileges"],
        "extra_hosts": {EDGE_NAME: edge_address},
    }


c = get_config()

c.JupyterHub.bind_url = "http://127.0.0.1:8000/jupyter/"
c.JupyterHub.hub_bind_url = "http://127.0.0.1:8081"
c.ConfigurableHTTPProxy.api_url = "http://127.0.0.1:8001"
c.ConfigurableHTTPProxy.pid_file = str(state_dir / "proxy.pid")
c.JupyterHub.db_url = f"sqlite:///{state_dir / 'jupyterhub.sqlite'}"
c.JupyterHub.cookie_secret_file = str(state_dir / "cookie_secret")
c.JupyterHub.authenticator_class = "null"
c.JupyterHub.spawner_class = "docker"

c.JupyterHub.services = [
    {"name": "reva-studio", "api_token": service_token},
    {
        "name": "idle-culler",
        "command": [
            sys.executable,
            "-m",
            "jupyterhub_idle_culler",
            f"--timeout={idle_timeout}",
            f"--cull-every={CULL_EVERY_SECONDS}",
        ],
    },
]
c.JupyterHub.load_roles = [
    {
        "name": "reva-studio",
        "services": ["reva-studio"],
        "scopes": ["admin:users", "servers", "tokens", "access:servers"],
    },
    {
        "name": "idle-culler",
        "services": ["idle-culler"],
        "scopes": ["list:users", "read:users:activity", "read:servers", "delete:servers"],
    },
]

c.Spawner.hub_connect_url = f"http://{EDGE_NAME}:{EDGE_PORT}"
c.Spawner.apply_user_options = apply_lab_options
c.Spawner.default_url = "/lab"
c.Spawner.start_timeout = 120
c.Spawner.http_timeout = 60

c.DockerSpawner.image = IMAGE
c.DockerSpawner.network_name = NETWORK
c.DockerSpawner.remove = True
c.DockerSpawner.notebook_dir = HOME
c.DockerSpawner.cpu_limit = CPU_LIMIT
c.DockerSpawner.extra_host_config = host_config
