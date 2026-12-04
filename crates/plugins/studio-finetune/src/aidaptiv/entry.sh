set -euo pipefail

fail() {
    echo "reva: $*" >&2
    exit 1
}

[ -n "${REVA_POD_UID:-}" ] || fail "the job does not know its own pod id, so it cannot find its GPU share; it was not started"
[ -r "$REVA_DEVICE_CHECKPOINT" ] || fail "the GPU assignment record is not mounted at $REVA_DEVICE_CHECKPOINT; it was not started"

assigned=$(python3 - "$REVA_DEVICE_CHECKPOINT" "$REVA_POD_UID" "$REVA_GPU_RESOURCE" <<'PY'
import json
import sys

path, pod, resource = sys.argv[1:4]
with open(path) as handle:
    data = json.load(handle).get("Data", {})
found = []
for entry in data.get("PodDeviceEntries") or []:
    if entry.get("PodUID") != pod or entry.get("ResourceName") != resource:
        continue
    ids = entry.get("DeviceIDs") or []
    if isinstance(ids, dict):
        for group in ids.values():
            found.extend(group or [])
    else:
        found.extend(ids)
if len(set(found)) != 1:
    sys.exit(1)
print(found[0])
PY
) || fail "no single GPU share is recorded for this job; it was not started, to keep the other GPU users safe"

parent=$(nvidia-smi -L | awk -v id="$assigned" '
    /^GPU [0-9]+:/ { match($0, /UUID: [^)]+/); gpu = substr($0, RSTART + 6, RLENGTH - 6) }
    index($0, id) { print gpu; exit }
')
[ -n "$parent" ] || fail "GPU share $assigned is not on this node; it was not started"
minor=$(nvidia-smi --query-gpu=uuid,minor_number --format=csv,noheader | awk -F', *' -v id="$parent" '$1 == id { print $2 }')
[ -n "$minor" ] || fail "the device of GPU $parent could not be found; it was not started"

for node in /dev/nvidia[0-9]*; do
    [ "$node" = "/dev/nvidia$minor" ] || rm -f "$node"
done
[ "$(ls -d /dev/nvidia[0-9]* | wc -l)" -eq 1 ] || fail "other GPUs are still visible; it was not started"

export REVA_GPU_UUID="$assigned"
export CUDA_VISIBLE_DEVICES="$assigned"
site=$(python3 -c 'import site; print(site.getsitepackages()[0])')
printf '%s\n' 'import os; os.environ["CUDA_VISIBLE_DEVICES"] = os.environ["REVA_GPU_UUID"] if os.environ.get("CUDA_VISIBLE_DEVICES", "0") in ("", "0") else os.environ["CUDA_VISIBLE_DEVICES"]' > "$site/reva_gpu_pin.pth"
echo "reva: pinned to GPU share $assigned"

[ -e "$REVA_DATA_PATH" ] || fail "the dataset $REVA_DATA_PATH is not in the shared datasets folder; copy it there and start the run again"

mkdir -p "$REVA_CONFIG_DIR" "$REVA_OFFLOAD_DIR" "$REVA_OUTPUT_DIR"
printf '%s' "$REVA_ENV_CONFIG" > "$REVA_CONFIG_DIR/env.yaml"
printf '%s' "$REVA_EXP_CONFIG" > "$REVA_CONFIG_DIR/exp.yaml"
printf '%s' "$REVA_DATA_CONFIG" > "$REVA_CONFIG_DIR/dataset.yaml"

cleanup() {
    rm -rf "$REVA_OFFLOAD_DIR"
}
trap cleanup EXIT

"$REVA_PROGRAM" --env_config "$REVA_CONFIG_DIR/env.yaml" --exp_config "$REVA_CONFIG_DIR/exp.yaml" &
child=$!
trap 'kill -TERM "$child" 2>/dev/null || true' TERM
status=0
wait "$child" || status=$?
if [ "$status" -gt 128 ] && kill -0 "$child" 2>/dev/null; then
    status=0
    wait "$child" || status=$?
fi
if [ "$status" -eq 0 ]; then
    echo "reva: training finished"
else
    echo "reva: aiDAPTIV stopped with exit code $status; the lines above say why" >&2
fi
exit "$status"
