# Open questions

Questions raised while building. Each names the work package that raised it and what is blocked. Questions known at design time are in ARCHITECTURE.md section 15.

## WP-10 Rancher Kubernetes adapter

- **Cluster-wide read access to pods.** GPU use on a node is the sum of the GPU requests of the pods running on it, and the vLLM servers that hold GPUs run outside REVA AI Studio's namespaces. `KubernetesProvider::gpu_nodes` therefore lists pods in all namespaces (read only, running pods only). The service account described in ARCHITECTURE section 3.3 reads nodes and metrics but not pods outside its namespaces. Can MiPhi add `list pods` at cluster scope to that role? Until then `gpu_nodes` answers that the service account may not list pods in all namespaces. Blocks: free-slice figures from the live cluster (Gate 1 live test, Wave 3).
