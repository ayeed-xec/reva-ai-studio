# A second copy of every backup, off the cluster

The nightly `studio-backup` CronJob writes its archive to `/var/lib/reva-studio/backups`, which is on the same volume as the data it protects. This directory is an optional kustomize component that makes the same job copy each finished archive to a second volume. It is off by default: nothing changes until you do the steps below.

## What it does when it is on

- Mounts the PersistentVolumeClaim `studio-backup-offsite` at `/var/lib/reva-studio-offsite` in the backup pod.
- Adds `--copy-to /var/lib/reva-studio-offsite` to the backup command. After the archive is written, the tool copies it there, reads the copy back and compares its SHA-256 with the archive's. A copy that does not match is deleted.
- Records the result with the run. The portal page **Administration > Backups** shows **Copied and checked** or **Copy failed** with the reason for every run.
- Keeps the newest 14 archives in the second directory too, the same number as in the first.
- If the copy fails, the archive on the first volume is kept, the job ends as failed and Kubernetes retries it once.

## Turn it on

1. Give the cluster a claim named `studio-backup-offsite` in the `reva-studio` namespace, in one of the two ways below.
2. Add the component to `deploy/k8s/kustomization.yaml`:

   ```yaml
   components:
     - backup-offsite
   ```

3. Apply as usual:

   ```bash
   kubectl apply -k deploy/k8s
   ```

4. Run the job once by hand and check the result on the Backups page:

   ```bash
   kubectl -n reva-studio create job --from=cronjob/studio-backup studio-backup-offsite-check
   ```

To turn it off again, remove the `components` entry and apply. The archives already copied stay where they are.

## Way 1: an NFS export

1. On the NFS server, export a directory that user id 10001 and group id 10001 can write to (the backup pod runs as 10001:10001, and Kubernetes does not change ownership on NFS). Do not squash that user to `nobody` unless `nobody` can write there.
2. Copy `nfs-volume.example.yaml`, set `server`, `path` and the size, and apply it:

   ```bash
   kubectl apply -f deploy/k8s/backup-offsite/nfs-volume.example.yaml
   ```

3. Every node that can run the backup pod needs the NFS client installed (`nfs-common` on Ubuntu). The pod runs on the node that runs `studio-server`.

## Way 2: another PersistentVolumeClaim

Use this for storage that is not the Longhorn pool the data is on, for example a claim from a different StorageClass that is backed by another machine.

1. Create a claim named `studio-backup-offsite` in the `reva-studio` namespace, sized for 14 archives.
2. If the claim has another name, change `claimName` in `cronjob-patch.yaml` to match.
3. The backup pod is pinned to the node that runs `studio-server`. A `ReadWriteOnce` claim must be attachable on that node; `ReadWriteMany` works anywhere.

A second claim on the same Longhorn pool is not an off-cluster copy: it is lost with the cluster.

## Keep in mind

- Archives hold the whole database and every secret. Protect the second location as you protect the first: only the people who may restore the studio should be able to read it. The tool writes each copy at mode 0600.
- The second directory must already exist when the job runs. The tool refuses to create it, so that a volume that failed to mount is reported instead of being silently replaced by a directory on local disk.
- `--copy-to` also works outside Kubernetes: `studio-backup backup --config <studio.toml> --out <dir> --copy-to <second dir>`.
