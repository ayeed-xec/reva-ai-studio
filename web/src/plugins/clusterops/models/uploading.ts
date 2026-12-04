import { answerOf, refusal, StudioApiError, studioApi } from '../../../api/client';
import type { ClusterUpload } from '../api';

export const PART_BYTES = 16 * 1024 * 1024;

export interface PickedFile {
  path: string;
  file: File;
}

export interface PickedFolder {
  folder: string;
  files: PickedFile[];
}

export interface Sent {
  sent: number;
  total: number;
  file: string;
}

function hidden(path: string) {
  return path.split('/').some((part) => part.startsWith('.'));
}

export function pickedFolder(chosen: readonly File[]): PickedFolder {
  const first = chosen[0]?.webkitRelativePath ?? '';
  const folder = first.includes('/') ? (first.split('/')[0] ?? '') : '';
  const files = chosen
    .map((file) => {
      const relative = file.webkitRelativePath === '' ? file.name : file.webkitRelativePath;
      const path = folder !== '' && relative.startsWith(`${folder}/`) ? relative.slice(folder.length + 1) : relative;
      return { path, file };
    })
    .filter((picked) => !hidden(picked.path))
    .sort((left, right) => left.path.localeCompare(right.path));
  return { folder, files };
}

export function sameFiles(upload: ClusterUpload, picked: PickedFolder, folder: string) {
  if (upload.folder !== folder || upload.files.length !== picked.files.length) {
    return false;
  }
  const sizes = new Map(upload.files.map((file) => [file.path, file.bytes]));
  return picked.files.every((each) => sizes.get(each.path) === each.file.size);
}

export function startUpload(folder: string, picked: PickedFolder): Promise<ClusterUpload> {
  return answerOf(
    studioApi.POST('/api/clusterops/models/uploads', {
      body: {
        folder,
        files: picked.files.map((each) => ({
          path: each.path,
          bytes: each.file.size,
        })),
      },
    }),
  );
}

async function sendPart(upload: string, path: string, offset: number, part: Blob): Promise<number> {
  const query = new URLSearchParams({ path, offset: String(offset) });
  const response = await fetch(
    `${window.location.origin}/api/clusterops/models/uploads/${encodeURIComponent(upload)}/parts?${query.toString()}`,
    {
      method: 'PUT',
      headers: { 'content-type': 'application/octet-stream' },
      body: part,
    },
  );
  const body: unknown = await response.json().catch(() => undefined);
  if (!response.ok) {
    throw refusal(response, body);
  }
  return (body as { received: number }).received;
}

async function receivedNow(upload: string, path: string): Promise<number> {
  const list = await answerOf(studioApi.GET('/api/clusterops/models/uploads'));
  return list.uploads.find((each) => each.id === upload)?.files.find((file) => file.path === path)?.received ?? 0;
}

export async function sendFiles(
  upload: ClusterUpload,
  picked: PickedFolder,
  onProgress: (sent: Sent) => void,
  stopped: () => boolean,
): Promise<void> {
  const received = new Map(upload.files.map((file) => [file.path, file.received]));
  const total = upload.total_bytes;
  let sent = upload.received_bytes;
  for (const { path, file } of picked.files) {
    let offset = received.get(path) ?? 0;
    while (offset < file.size) {
      if (stopped()) {
        return;
      }
      onProgress({ sent, total, file: path });
      const end = Math.min(offset + PART_BYTES, file.size);
      let now: number;
      try {
        now = await sendPart(upload.id, path, offset, file.slice(offset, end));
      } catch (error) {
        if (!(error instanceof StudioApiError) || error.status !== 409) {
          throw error;
        }
        now = await receivedNow(upload.id, path);
      }
      sent += now - offset;
      offset = now;
    }
  }
  onProgress({ sent: total, total, file: '' });
}
