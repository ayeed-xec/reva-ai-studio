import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Dataset = Schemas['Dataset'];
export type DatasetKind = Schemas['DatasetKind'];
export type DatasetList = Schemas['DatasetList'];
export type DatasetDetail = Schemas['DatasetDetail'];
export type DatasetDetails = Schemas['DatasetDetails'];
export type DatasetSync = Schemas['DatasetSync'];
export type DatasetPreview = Schemas['DatasetPreview'];
export type Storage = Schemas['DatasetStorage'];
export type StorageRequest = Schemas['DatasetStorageRequest'];
export type Usage = Schemas['DatasetUsage'];
export type OneDriveStatus = Schemas['OneDriveStatus'];
export type DriveItem = Schemas['OneDriveItem'];
export type DriveImport = Schemas['OneDriveImport'];
export type Batch = Schemas['CohortSummary'];

const LIVE_REFRESH = 5 * 1000;
const GIB = 1024 ** 3;
const MIB = 1024 ** 2;
const KIB = 1024;

export const datasetsKey = ['datasets'] as const;
export const onedriveKey = ['datasets', 'onedrive'] as const;

export function size(bytes: number) {
  if (bytes >= GIB) {
    return `${(bytes / GIB).toFixed(1)} GB`;
  }
  if (bytes >= MIB) {
    return `${(bytes / MIB).toFixed(1)} MB`;
  }
  if (bytes >= KIB) {
    return `${String(Math.ceil(bytes / KIB))} KB`;
  }
  return `${String(bytes)} bytes`;
}

export const kindLabels: Record<DatasetKind, string> = {
  reva: 'AI Lab library',
  private: 'Private (only me)',
  shared: 'Shared with everyone at REVA',
};

export const datasetsQuery = queryOptions({
  queryKey: datasetsKey,
  queryFn: () => answerOf(studioApi.GET('/api/datasets/datasets')),
});

export function isSyncMoving(sync: DatasetSync | null) {
  return sync !== null && sync.status !== 'ready' && sync.status !== 'failed';
}

export function datasetQuery(id: string) {
  return queryOptions({
    queryKey: [...datasetsKey, id],
    queryFn: () => answerOf(studioApi.GET('/api/datasets/datasets/{id}', { params: { path: { id } } })),
    refetchInterval: (query) => {
      const detail = query.state.data;
      return detail !== undefined && (isSyncMoving(detail.gpu) || isSyncMoving(detail.aidaptiv)) ? LIVE_REFRESH : false;
    },
  });
}

export function previewQuery(id: string, version: number | null) {
  return queryOptions({
    queryKey: [...datasetsKey, id, 'preview', version],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/datasets/datasets/{id}/preview', {
          params: { path: { id }, query: version === null ? {} : { version } },
        }),
      ),
  });
}

export function imageUrl(id: string, version: number, name: string) {
  const path = name.split('/').map(encodeURIComponent).join('/');
  return `/api/datasets/datasets/${encodeURIComponent(id)}/versions/${String(version)}/images/${path}`;
}

export const usageQuery = queryOptions({
  queryKey: [...datasetsKey, 'usage'],
  queryFn: () => answerOf(studioApi.GET('/api/datasets/usage')),
});

export const storageRequestsKey = [...datasetsKey, 'requests'] as const;

export const onedriveQuery = queryOptions({
  queryKey: onedriveKey,
  queryFn: () => answerOf(studioApi.GET('/api/datasets/onedrive')),
});

export function driveItemsQuery(folder: string | null) {
  return queryOptions({
    queryKey: [...onedriveKey, 'items', folder],
    queryFn: async () =>
      (
        await answerOf(
          studioApi.GET('/api/datasets/onedrive/items', { params: { query: folder === null ? {} : { folder } } }),
        )
      ).items,
  });
}

function isMoving(entry: DriveImport) {
  return entry.status === 'waiting' || entry.status === 'copying';
}

export const importsQuery = queryOptions({
  queryKey: [...onedriveKey, 'imports'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/datasets/onedrive/imports'))).imports,
  refetchInterval: (query) => (query.state.data?.some(isMoving) === true ? LIVE_REFRESH : false),
});

export function batchesQuery(everyBatch: boolean) {
  return queryOptions({
    queryKey: [...datasetsKey, 'batches', everyBatch],
    queryFn: async () =>
      (await answerOf(studioApi.GET(everyBatch ? '/api/people/cohorts' : '/api/people/teaching/cohorts'))).cohorts,
  });
}

export interface Progress {
  sent: number;
  total: number;
}

async function sendFile(upload: string, file: File) {
  const path = `/api/datasets/uploads/${encodeURIComponent(upload)}/files/${encodeURIComponent(file.name)}`;
  const response = await fetch(`${window.location.origin}${path}`, {
    method: 'PUT',
    headers: { 'content-type': 'application/octet-stream' },
    body: file,
  });
  if (!response.ok) {
    throw refusal(response, await response.json().catch(() => undefined));
  }
}

export async function upload(files: readonly File[], onProgress: (progress: Progress) => void): Promise<string> {
  const started = await answerOf(studioApi.POST('/api/datasets/uploads'));
  const total = files.length;
  try {
    const large = files.find((file) => file.size > started.max_file_bytes);
    if (large !== undefined) {
      throw new Error(`${large.name} is ${size(large.size)}. One file may be up to ${size(started.max_file_bytes)}.`);
    }
    const needed = files.reduce((sum, file) => sum + file.size, 0);
    if (needed > started.left_bytes) {
      throw new Error(`These files need ${size(needed)} and you have ${size(started.left_bytes)} of storage left.`);
    }
    for (const [index, file] of files.entries()) {
      onProgress({ sent: index, total });
      await sendFile(started.id, file);
    }
    onProgress({ sent: total, total });
    return started.id;
  } catch (error) {
    await discardUpload(started.id).catch(() => undefined);
    throw error;
  }
}

export function discardUpload(id: string) {
  return completed(studioApi.DELETE('/api/datasets/uploads/{id}', { params: { path: { id } } }));
}

export function createDataset(uploadId: string, details: DatasetDetails) {
  return answerOf(studioApi.POST('/api/datasets/datasets', { body: { upload_id: uploadId, ...details } }));
}

export function addVersion(id: string, uploadId: string) {
  return answerOf(
    studioApi.POST('/api/datasets/datasets/{id}/versions', { params: { path: { id } }, body: { upload_id: uploadId } }),
  );
}

export function updateDataset(id: string, details: DatasetDetails) {
  return completed(studioApi.PUT('/api/datasets/datasets/{id}', { params: { path: { id } }, body: details }));
}

export function deleteDataset(id: string) {
  return completed(studioApi.DELETE('/api/datasets/datasets/{id}', { params: { path: { id } } }));
}

export function setInNotebook(id: string, wanted: boolean) {
  const options = { params: { path: { id } } };
  return completed(
    wanted
      ? studioApi.PUT('/api/datasets/datasets/{id}/notebook', options)
      : studioApi.DELETE('/api/datasets/datasets/{id}/notebook', options),
  );
}

export function setInAidaptiv(id: string, wanted: boolean) {
  const options = { params: { path: { id } } };
  return completed(
    wanted
      ? studioApi.PUT('/api/datasets/datasets/{id}/aidaptiv', options)
      : studioApi.DELETE('/api/datasets/datasets/{id}/aidaptiv', options),
  );
}

export function retrySync(id: string) {
  return completed(studioApi.POST('/api/datasets/datasets/{id}/sync/retry', { params: { path: { id } } }));
}

export function setHidden(id: string, hidden: boolean, reason: string) {
  const options = { params: { path: { id } }, body: { reason } };
  return completed(
    hidden ? studioApi.POST('/api/datasets/datasets/{id}/hide', options) : studioApi.POST('/api/datasets/datasets/{id}/show', options),
  );
}

export function askForStorage(gib: number, reason: string) {
  return answerOf(studioApi.POST('/api/datasets/storage/requests', { body: { gib, reason } }));
}

export async function connectOneDrive() {
  return (await answerOf(studioApi.POST('/api/datasets/onedrive/connect'))).open;
}

export function disconnectOneDrive() {
  return completed(studioApi.DELETE('/api/datasets/onedrive'));
}

export function importFromOneDrive(itemId: string) {
  return answerOf(studioApi.POST('/api/datasets/onedrive/imports', { body: { item_id: itemId, dataset_id: null } }));
}
