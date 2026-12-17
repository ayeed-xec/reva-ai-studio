# Serving metrics: Prometheus scrapes the vLLM engines

One `PodMonitor` in namespace `reva-inference`. It tells the Prometheus of kube-prometheus-stack (release `reva-monitoring`, namespace `cattle-monitoring-system`) to read `/metrics` on port 8000 of each vLLM engine pod every 15 seconds. Studio's GPU overview then shows, per model, requests being answered and waiting, time to first word, whole-answer time and tokens per second. Until the series arrive it keeps the notice "Serving metrics are not collected yet".

This folder is not part of `deploy/k8s/kustomization.yaml`; apply it on its own. It changes nothing in the inference pods, and Studio needs no restart or setting. It has not been applied to the cluster yet: the three assumptions below were written without access to it, so check each one first.

## Check before applying

1. **Which pods are engines.** The manifest selects pods labelled `app=student-llm`, the label the vLLM production-stack operator is assumed to put on the pods of the `student-llm` engine. Check:

   ```bash
   kubectl -n reva-inference get pods --show-labels
   ```

   The engine pods (`student-llm-...`) must carry that label, and the router and cache pods must not. If the engines carry a different label, change `key` and `values` under `spec.selector` in `podmonitor.yaml`. To scrape a further engine, add its label value to `values`.

2. **Which PodMonitors Prometheus picks up.** The manifest carries the label `release: reva-monitoring`, the default selector of a kube-prometheus-stack release of that name. Check:

   ```bash
   kubectl get prometheus -A -o yaml
   ```

   In the output, `spec.podMonitorSelector` must match the labels in `podmonitor.yaml`: `matchLabels: {release: reva-monitoring}` matches as written, and an empty selector `{}` matches everything. If it names other labels, set them under `metadata.labels`. `spec.podMonitorNamespaceSelector` must be `{}` or match the labels of namespace `reva-inference` (`kubectl get namespace reva-inference --show-labels`).

3. **The port.** The engine container must declare container port 8000:

   ```bash
   kubectl -n reva-inference get deployment student-llm -o jsonpath='{.spec.template.spec.containers[*].ports}'
   ```

   `targetPort` is used because every prometheus-operator version accepts it. On prometheus-operator 0.77 or later it may be replaced by `portNumber: 8000`.

## Apply

```bash
kubectl apply -k deploy/k8s/serving-metrics
```

## Verify

The PodMonitor exists:

```bash
kubectl -n reva-inference get podmonitor vllm-engines
```

Within about a minute Prometheus lists one target per engine pod, each `up`:

```bash
kubectl -n cattle-monitoring-system port-forward svc/prometheus-operated 9090
```

```bash
curl -s 'http://127.0.0.1:9090/api/v1/targets?scrapePool=podMonitor/reva-inference/vllm-engines/0' | grep -o '"health":"[a-z]*"'
```

The series Studio reads exist, with a `model_name` label equal to the model name Studio lists:

```bash
curl -s 'http://127.0.0.1:9090/api/v1/query' --data-urlencode 'query=sum by (model_name) (vllm:num_requests_running)'
```

```bash
curl -s 'http://127.0.0.1:9090/api/v1/query' --data-urlencode 'query=count by (__name__) ({__name__=~"vllm:(num_requests_running|num_requests_waiting|time_to_first_token_seconds_bucket|e2e_request_latency_seconds_bucket|generation_tokens_total)"})'
```

The second query must name all five series. If the cluster's vLLM version names one differently, change its constant in `crates/studio-cluster/src/prometheus/promql.rs`; the names are kept there and nowhere else.

Then open GPU overview → More detail → Model serving latency and queue. The notice is gone and the counts show. Time to first word and whole-answer time read "No data" until the model has answered a request in the last five minutes; speed reads 0 tokens/s while it is idle.

## Remove

```bash
kubectl delete -k deploy/k8s/serving-metrics
```

Prometheus stops scraping within a minute and Studio shows the notice again once the last samples age out (about five minutes).
