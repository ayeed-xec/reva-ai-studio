#!/bin/sh
set -eu

usage() {
    printf '%s\n' "usage: migrate-homes.sh [--dry-run] --image IMAGE [--source DIR] [--namespace NAME]" \
        "                        [--storage-class NAME] [--size SIZE] [--user NAME]..." >&2
    exit 2
}

SOURCE=/var/lib/docker/volumes
NAMESPACE=reva-notebooks
STORAGE_CLASS=longhorn
SIZE=5Gi
IMAGE=
DRY_RUN=0
USERS=

while [ $# -gt 0 ]; do
    case "$1" in
        --dry-run) DRY_RUN=1; shift ;;
        --image) [ $# -ge 2 ] || usage; IMAGE=$2; shift 2 ;;
        --source) [ $# -ge 2 ] || usage; SOURCE=$2; shift 2 ;;
        --namespace) [ $# -ge 2 ] || usage; NAMESPACE=$2; shift 2 ;;
        --storage-class) [ $# -ge 2 ] || usage; STORAGE_CLASS=$2; shift 2 ;;
        --size) [ $# -ge 2 ] || usage; SIZE=$2; shift 2 ;;
        --user) [ $# -ge 2 ] || usage; USERS="$USERS $2"; shift 2 ;;
        *) usage ;;
    esac
done

[ -n "$IMAGE" ] || usage
[ -d "$SOURCE" ] || { echo "source directory $SOURCE does not exist" >&2; exit 1; }
command -v kubectl >/dev/null 2>&1 || { echo "kubectl is not installed" >&2; exit 1; }
command -v sha256sum >/dev/null 2>&1 || { echo "sha256sum is not installed" >&2; exit 1; }

HOME_DIR=/home/student
MARKER=.reva-migrated
PREFIX=reva-home-

pvc_name() {
    suffix=$(printf '%s' "$1" | LC_ALL=C od -An -v -tu1 | LC_ALL=C awk '{
        for (i = 1; i <= NF; i++) {
            b = $i
            if ((b >= 48 && b <= 57) || (b >= 97 && b <= 122)) printf "%c", b
            else printf "-%02x", b
        }
    }')
    printf '%s%s' "$PREFIX" "$suffix"
}

manifest_hash() {
    (cd "$1" && find . -type f ! -path "./$MARKER" -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1)
}

helper_pod() {
    printf 'reva-migrate-%s' "$(printf '%s' "$1" | sha256sum | cut -c1-12)"
}

create_helper() {
    cat <<EOF | kubectl --namespace "$NAMESPACE" apply -f - >/dev/null
apiVersion: v1
kind: Pod
metadata:
  name: $2
spec:
  restartPolicy: Never
  automountServiceAccountToken: false
  securityContext:
    runAsUser: 1000
    runAsGroup: 1000
    fsGroup: 1000
    runAsNonRoot: true
    seccompProfile:
      type: RuntimeDefault
  containers:
    - name: copy
      image: $IMAGE
      command: ["sleep", "3600"]
      securityContext:
        allowPrivilegeEscalation: false
        capabilities:
          drop: ["ALL"]
      volumeMounts:
        - name: home
          mountPath: $HOME_DIR
  volumes:
    - name: home
      persistentVolumeClaim:
        claimName: $1
EOF
}

ensure_pvc() {
    cat <<EOF | kubectl --namespace "$NAMESPACE" apply -f - >/dev/null
apiVersion: v1
kind: PersistentVolumeClaim
metadata:
  name: $1
spec:
  accessModes: ["ReadWriteOnce"]
  storageClassName: $STORAGE_CLASS
  resources:
    requests:
      storage: $SIZE
EOF
}

migrate_user() {
    user=$1
    dir="$SOURCE/$PREFIX$user/_data"
    pvc=$(pvc_name "$user")
    if [ ! -d "$dir" ]; then
        echo "skip $user: no volume at $dir"
        return 0
    fi
    files=$(find "$dir" -type f | wc -l | tr -d ' ')
    source_hash=$(manifest_hash "$dir")
    if [ "$DRY_RUN" -eq 1 ]; then
        state=$(kubectl --namespace "$NAMESPACE" get pvc "$pvc" -o name 2>/dev/null || echo "will be created")
        echo "dry-run $user -> $pvc ($files files, manifest $source_hash, claim: $state)"
        return 0
    fi
    ensure_pvc "$pvc"
    pod=$(helper_pod "$pvc")
    kubectl --namespace "$NAMESPACE" delete pod "$pod" --ignore-not-found --wait=true >/dev/null
    create_helper "$pvc" "$pod"
    if ! kubectl --namespace "$NAMESPACE" wait --for=condition=Ready "pod/$pod" --timeout=300s >/dev/null; then
        kubectl --namespace "$NAMESPACE" delete pod "$pod" --ignore-not-found --wait=false >/dev/null
        echo "FAILED $user: the helper pod did not start (is the user's notebook running?)" >&2
        return 1
    fi
    status=0
    done_hash=$(kubectl --namespace "$NAMESPACE" exec "$pod" -- sh -c "cat $HOME_DIR/$MARKER 2>/dev/null || true")
    if [ -n "$done_hash" ]; then
        if [ "$done_hash" = "$source_hash" ]; then
            echo "ok $user: already migrated"
        else
            echo "skip $user: already migrated, source changed since; cluster copy kept"
        fi
    else
        tar -C "$dir" -cf - . | kubectl --namespace "$NAMESPACE" exec -i "$pod" -- tar -C "$HOME_DIR" --no-same-owner -xf -
        target_hash=$(kubectl --namespace "$NAMESPACE" exec "$pod" -- sh -c "cd $HOME_DIR && find . -type f ! -path ./$MARKER -print0 | LC_ALL=C sort -z | xargs -0 -r sha256sum | sha256sum | cut -d' ' -f1")
        if [ "$target_hash" = "$source_hash" ]; then
            kubectl --namespace "$NAMESPACE" exec "$pod" -- sh -c "printf '%s' '$source_hash' > $HOME_DIR/$MARKER"
            echo "ok $user: $files files copied, checksums match"
        else
            echo "FAILED $user: checksums differ after copy (source $source_hash, cluster $target_hash)" >&2
            status=1
        fi
    fi
    kubectl --namespace "$NAMESPACE" delete pod "$pod" --ignore-not-found --wait=false >/dev/null
    return "$status"
}

if [ -z "$USERS" ]; then
    for volume in "$SOURCE"/"$PREFIX"*; do
        [ -d "$volume" ] || continue
        USERS="$USERS ${volume##*/"$PREFIX"}"
    done
fi

failed=0
for user in $USERS; do
    case "$user" in
        *[!A-Za-z0-9._-]* | "") echo "skip $user: not a plain user name" >&2; failed=1; continue ;;
    esac
    migrate_user "$user" || failed=1
done

exit "$failed"
