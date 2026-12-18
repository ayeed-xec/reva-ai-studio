# Booking-driven GPU card lending

The studio lends whole GPU cards to bookings and gives them back to inference afterwards. Nothing here is applied by the studio or by CI: the cluster administrator applies it once, then turns lending on in `studio.toml`.

## What the studio does on the cluster

| Step | Call | Namespace | Permission |
| --- | --- | --- | --- |
| Drain the card's engine | patch `VLLMRuntime` `spec.deploymentConfig.replicas` to 0, later back to 1 | `reva-inference` | `vllmruntimes`: get, patch |
| Wait until the engine is idle | list pods named after the engine | `reva-inference` | `pods`: list |
| Write the MIG layout | create a privileged Job pinned to the node; it writes `/etc/reva/mig-layout` and restarts `reva-mig-layout.service` | `reva-gpu-admin` | `jobs`: list, create, delete |
| Let DCGM see the new slices | delete the node's `app=nvidia-dcgm-exporter` pod | `gpu-monitoring` | `pods`: list, delete |
| Start the booker's session | create the session pod asking for `nvidia.com/mig-<profile>` | `[booking.sessions] namespace` | already granted to the compute token |

## Before turning it on

1. Apply `namespace.yaml`. The layout Job needs `hostPID` and `privileged`, so the namespace allows privileged pods. Nothing else runs there.
2. Replace `CONSOLE_TOKEN_USER` in `rbac.yaml` with the Rancher user behind `[clusterops] token_file`, then apply it.
3. On every GPU node, `reva-mig-layout.service` must read `/etc/reva/mig-layout` (one line per GPU, such as `0 4g.96gb` or `1 2g.48gb,2g.48gb`; `none` turns MIG off for a whole card) and change only the GPUs whose line changed. If it re-creates every GPU's slices, lending card D also stops card C's engine.
4. The `[clusterops.serving] helper_image` must contain `nsenter` and `sh` (busybox has both). The Job enters the host's namespaces with them to run `systemctl`.
5. The device plugin must run with `mig-strategy: mixed` and re-advertise slices after the unit restarts, so `nvidia.com/mig-1g.24gb`, `mig-2g.48gb` and `mig-4g.96gb` appear on the node.
6. The DCGM exporter pods in `gpu-monitoring` must carry the label `app=nvidia-dcgm-exporter`.
7. List the cards in `studio.toml`, in the order the studio should lend them. Card A is listed but never lent:

```toml
[[booking.cards]]
id = "A"
node = "worker-2"
gpu = 0
engine = "student-llm"
serving_layout = "none"
lendable = false

[[booking.cards]]
id = "D"
node = "worker-1"
gpu = 1
engine = "student-llm4"
serving_layout = "4g.96gb"
lendable = true

[[booking.cards]]
id = "C"
node = "worker-1"
gpu = 0
engine = "student-llm3"
serving_layout = "4g.96gb"
lendable = true

[[booking.cards]]
id = "B"
node = "worker-2"
gpu = 1
engine = "student-llm2"
serving_layout = "none"
lendable = true
lab = true
```

The `booking.book_card` permission goes to researchers, faculty (mentors), management (HODs and directors) and admins; `booking.book_lab_card` goes to faculty.
