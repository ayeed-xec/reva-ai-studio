# Open questions

Questions raised while building. Each names the work package that raised it and what is blocked. Questions known at design time are in ARCHITECTURE.md section 15.

## WP-10 Rancher Kubernetes adapter

- **Cluster-wide read access to pods.** GPU use on a node is the sum of the GPU requests of the pods running on it, and the vLLM servers that hold GPUs run outside REVA AI Studio's namespaces. `KubernetesProvider::gpu_nodes` therefore lists pods in all namespaces (read only, running pods only). The service account described in ARCHITECTURE section 3.3 reads nodes and metrics but not pods outside its namespaces. Can MiPhi add `list pods` at cluster scope to that role? Until then `gpu_nodes` answers that the service account may not list pods in all namespaces. Blocks: free-slice figures from the live cluster (Gate 1 live test, Wave 3).

## WP-12 Prometheus

1. **Which label names a MIG instance.** The adapter keys a MIG instance by the DCGM exporter's `GPU_I_ID` label, next to `Hostname` and `gpu`. On the cluster only `GPU_I_PROFILE` has been confirmed so far. To confirm, run `count by (Hostname, gpu, GPU_I_ID, GPU_I_PROFILE) (DCGM_FI_DEV_FB_USED)` through the service proxy. Until then, per-slice readings on partitioned GPUs may read as no data. This affects the monitoring screen's nine units and idle reclaim.
2. **Whether `Hostname` is the node name.** The adapter treats `Hostname` as the Kubernetes node name, so that readings line up with the nodes `ComputeProvider` lists. If the exporter reports its own pod name there, no reading will match a node. This affects every GPU reading.
3. **What signal shows a MIG slice is idle.** DCGM does not report `DCGM_FI_DEV_GPU_UTIL` per MIG instance, so a slice's utilisation reads as no data. Reclaim after 20 minutes idle (ARCHITECTURE section 6.5) needs another signal on MIG slices, such as `DCGM_FI_PROF_GR_ENGINE_ACTIVE`, if the exporter collects profiling fields. This affects idle reclaim on MIG slices.
4. **What the vLLM series are called.** The ServiceMonitor in ARCHITECTURE section 15, item 7, does not exist yet. Once it does, confirm that the engines export `vllm:time_to_first_token_seconds_bucket`, `vllm:num_requests_running` and `vllm:num_requests_waiting`, with a `model_name` label equal to the router's model id. Until then, the serving panels read as no data.

## WP-13 JupyterHub on rivo

1. **Package mirror for student containers.** Containers have no route to the internet; `pip install` goes to the edge at `/pypi/`, which forwards to the mirror given to `install.sh`. Which mirror serves rivo (a local bandersnatch or devpi, or one the university runs), and does it publish a PEP 503 index at `<root>/simple/` with file links under the same root? Blocks: installing extra packages in server notebooks. Labs that use only the image's libraries are not blocked.
2. **Who owns the file store.** The hub reads lab bundles from `STUDIO_BLOB_ROOT` and `install.sh` adds `reva-hub` to the `reva-studio` group when that group exists. The store must be group-readable for server labs to open with their bundle. Blocks: server labs with a bundle, once the store's owner is fixed by the host install (WP-52).

## WP-11 vLLM router

1. The routers' `GET /v1/models` does not say what a model serves, so the adapter treats a model as an embedding model only when it appears in that tier's `embedding_models` setting; every other listed model is offered for chat and completions. Can the routers report each model's task (vLLM's `--task` or the model card), or should the platform keep this list? Until one of these is decided, a newly deployed embedding model appears as a chat model until it is added to `embedding_models` in the `[inference]` section of `studio.toml`.
2. The stream fixture in `crates/studio-cluster/tests/vllm/fixtures/` follows vLLM's documented chunk format; re-record it from each router once REVA AI Studio's router keys exist, to confirm the routers pass chunks through unchanged.

## WP-44 Fine-tune

1. **Which trainer image runs LoRA and QLoRA.** `[finetune] trainer_image` and `trainer_command` name it; the plugin passes `--template`, `--base-model`, `--dataset`, `--lora-rank`, `--epochs` and `--output`. The image must run as a non-root user with no added capabilities. The current aiDAPTIV image runs privileged (ARCHITECTURE section 9), so it cannot be used. This blocks every fine-tune run on the cluster.
2. **Where adapters, checkpoints and datasets live.** `[finetune] artefact_root` is the path each run writes `<run id>/adapter` and `<run id>/checkpoints` under, and datasets are named by path. `ComputeProvider` mounts no volumes, so the image has to reach both by itself, or the workload specification needs a volume. This affects every artefact a run records.

## WP-40 Monitoring

1. **Which GPU unit a pod holds.** Kubernetes tells which node a pod runs on and which GPU resource it requested, but not which GPU index or MIG instance the device plugin gave it. The DCGM exporter can add `namespace` and `pod` labels to its series when pod mapping is on. To confirm, run `count by (Hostname, gpu, GPU_I_ID, namespace, pod) (DCGM_FI_DEV_FB_USED)` through the service proxy. Until then, the monitoring screen lists each booked workload against its node and requested resource, not against a single unit.
2. **The alert thresholds.** Alerts fire at 82 °C GPU temperature and at a 30 s p95 time to first token, the values in the prototype's alert rules and the class-of-60 goal. Confirm both with MiPhi and the AI Lab, and whether a GPU memory alert is wanted; that needs each unit's memory size, which neither Prometheus nor `studio.toml` gives today.

## WP-30 and WP-31 Slices and booking

1. **What Student GPU 1 advertises once it is partitioned.** Today `worker-2` advertises `nvidia.com/gpu` with a count of 2 (both GPUs whole) and `worker-1` advertises `nvidia.com/mig-2g.48gb` with a count of 4. The booking plugin seeds `booking_slices` from `[booking] slices` in `studio.toml`, so S1 to S4 need the resource name the device plugin will advertise for a 24 GB MIG instance on the RTX PRO 6000, and the MIG instance id of each. Until that is known, configured 24 GB slices show as drift ("not advertised"), and student bookings can only be configured against whole GPUs. Blocks: student bookings on the real cluster.
2. **What a booked session runs.** Check-in creates one labelled pod in `[booking] sessions.namespace` from `sessions.image` and `sessions.command`. Which namespace (`reva-finetune` is assumed), which image (a notebook or SSH-able image with the lab libraries), and how the holder reaches it (through the notebooks proxy, WP-23 and WP-45) are not decided. Blocks: Gate 3 on the real cluster.
3. **Pods outside REVA AI Studio's namespaces.** The reconcile job lists workloads only in `[booking] reconcile_namespaces`. A pod holding a slice from any other namespace is invisible to it until the service account may list pods at cluster scope, the access the WP-10 question above asks for. Blocks: complete drift reports.

## WP-33 Queue

1. **Which claim holds researcher checkpoints.** Each queued job mounts the persistent volume claim `[queue] checkpoint_claim` at `<queue.checkpoint_root>/<user id>`, using the sub-folder `<user id>` of the claim, so a job sees only its own researcher's folders. `CHECKPOINT_DIR` is `<queue.checkpoint_root>/<user id>/<checkpoint folder>/` and a resumed job gets the same folder. The claim must exist in `reva-finetune` (ReadWriteMany, Longhorn or NFS, never a host path) and its sub-folders must be writable by the image's non-root user. How large should it be? Blocks: queued jobs starting on the real cluster.
2. **What the job image must contain.** The researcher's command runs as given, with `CHECKPOINT_DIR` set and the time limit enforced by the Job's `activeDeadlineSeconds`. At the limit the cluster stops the pod with its default 30-second grace, so the training script should write checkpoints as it goes. The images must run as a non-root user. Which images go on the allowed list?
3. **Kueue on the cluster.** `deploy/cluster/kueue/` holds a ResourceFlavor for the 48 GB share on nodes labelled `reva.miphi.ai/workload=researcher`, a ClusterQueue `researcher-pool` with a quota of four shares and 256 GiB of memory for `reva-finetune`, and a LocalQueue `researcher-jobs`. Is Kueue installed, which version, and is its Job integration on? REVA AI Studio hands a job to Kueue only when the shares it needs are free on the nodes and not held by a booking that is due now, so Kueue's quota no longer has to know about bookings or research models. Blocks: queued jobs starting on the cluster.
4. **Pod Security on the cluster.** Studio already writes a locked-down pod for every session and job, queued jobs included (non-root, seccomp RuntimeDefault, no service account token; `a_queued_job_keeps_the_locked_down_pod_and_mounts_only_its_checkpoint_claim` checks it), so the code part is done. What is left for the cluster owner: is Pod Security `restricted` enforced on `reva-finetune` and `reva-sessions` as a second guard?
