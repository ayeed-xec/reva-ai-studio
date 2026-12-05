# Notebook hub on rivo (stage 1)

Server notebooks for the pilot class run on `rivo.race.reva.edu.in`: JupyterHub as a systemd unit, one Docker container per student. Student code shares the machine with REVA AI Studio, its database and the cluster keys, so every container is fenced in from its first start (ARCHITECTURE sections 6.3 and 9).

## What `install.sh` sets up

| Piece | Where | What it does |
|---|---|---|
| Hub and proxy | `reva-jupyterhub.service`, `/opt/reva-jupyterhub` | Hub API on `127.0.0.1:8081`, proxy on `127.0.0.1:8000`, proxy API on `127.0.0.1:8001`, all under `/jupyter/`. Runs as `reva-hub`, which is in the `docker` group. |
| Notebook image | `reva-notebook:1` | Python 3.12, JupyterLab, numpy, pandas, scikit-learn, matplotlib, the OpenAI client and CPU PyTorch. Runs as `student` (uid 1000). |
| Student containers | Docker network `reva-notebooks` (bridge `reva-nb0`) | Internal network, no traffic between containers. Read-only root, `/tmp` in memory, every capability dropped, `no-new-privileges`, 256 processes, 1 CPU, memory from the lab (256 to 4096 MiB, no swap). Home is the volume `reva-home-<user>`; a lab bundle is unpacked once, without `checks.py` and `solution.ipynb`, and mounted read-only at `/srv/lab`, then copied into `~/labs/...` without overwriting the student's edits. |
| Edge | `/etc/nginx/conf.d/reva-notebook-edge.conf` | The only listener a container can reach, on the network's gateway address, port 8100, named `studio-edge` inside containers. It passes the four hub calls a notebook server makes about itself, the gateway at `/api/gateway/`, and the package mirror at `/pypi/`. Everything else answers 403. |
| Firewall | `reva-notebook-firewall.service` | Traffic from `reva-nb0` to the host may only open new connections to port 8100; nothing from `reva-nb0` is forwarded anywhere. |
| Idle culler | Hub service `idle-culler` | Stops a server after `STUDIO_HUB_IDLE_TIMEOUT_SECONDS` (1800) without activity. The home volume stays. |
| Site snippet | `/etc/nginx/snippets/reva-jupyter.conf` | `location /jupyter/` with WebSocket upgrade, to REVA AI Studio on `127.0.0.1:8787`, which adds the user's hub token. |

## Install

Docker, nginx, Node.js with npm, `python3-venv` and `gettext-base` must be on the host. Then, as root:

```bash
sh deploy/rivo/jupyterhub/install.sh MIRROR_ROOT_URL
```

`MIRROR_ROOT_URL` is the package mirror's root, ending in `/`; the edge expects a PEP 503 index at `<root>/simple/`. Running the script again upgrades in place and keeps the service token and `/etc/reva-studio/jupyterhub.env`.

Add one line to the rivo site's `server` block, then reload nginx:

```nginx
include /etc/nginx/snippets/reva-jupyter.conf;
```

REVA AI Studio reads the service token from `/etc/reva-studio/jupyterhub_token` (written when the `reva-studio` user exists) and reaches the hub at `http://127.0.0.1:8000/jupyter/`.

## Check a host

Both checks start a real server and need a lab bundle in the file store:

```bash
sudo python3 deploy/rivo/jupyterhub/checks/isolation.py --token-file /etc/reva-studio/jupyterhub/service_token --bundle labs/intro-to-numpy/v3/bundle.zip
```

```bash
sudo python3 deploy/rivo/jupyterhub/checks/idle_stop.py --token-file /etc/reva-studio/jupyterhub/service_token --within 2000
```

`isolation.py` inspects the container's settings from the host, then runs `probe.py` inside it as the student: no root, no capabilities, no Docker socket, no host mounts or processes, the limits in force, and no connection to any host or container address on the ports of SSH, HTTP, Docker, Postgres, the hub, the proxy or REVA AI Studio; the gateway and the mirror still answer through the edge. CI runs the same checks, with a 90 second idle timeout, on every pull request.
