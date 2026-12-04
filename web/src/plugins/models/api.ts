import { queryOptions } from '@tanstack/react-query';
import { StudioApiError, answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type ModelList = Schemas['OwnModelList'];
export type ModelSummary = Schemas['OwnModelSummary'];
export type ModelDetail = Schemas['OwnModelDetail'];
export type ModelState = Schemas['OwnModelState'];
export type ModelEngine = Schemas['OwnModelEngine'];
export type ModelRequest = Schemas['OwnModelRequest'];
export type RequestState = Schemas['OwnModelRequestState'];
export type RequestDraft = Schemas['OwnModelRequestDraft'];
export type Booking = Schemas['OwnModelBooking'];

const LIVE_REFRESH = 5 * 1000;
const PART = 8 * 1024 * 1024;
const TRIES = 5;
const GIB = 1024 ** 3;
const MIB = 1024 ** 2;

export const modelsKey = ['models'] as const;

export function size(bytes: number) {
  if (bytes >= GIB) {
    return `${(bytes / GIB).toFixed(1)} GB`;
  }
  if (bytes >= MIB) {
    return `${(bytes / MIB).toFixed(1)} MB`;
  }
  return `${String(Math.ceil(bytes / 1024))} KB`;
}

export const stateLabels: Record<ModelState, string> = {
  downloading: 'Downloading',
  uploading: 'Waiting for files',
  checking: 'Checking',
  ready: 'Ready to test',
  failed: 'Needs attention',
};

export const requestLabels: Record<RequestState, string> = {
  waiting: 'Waiting for an administrator',
  copying: 'Approved, copying files',
  approved: 'Approved, waiting to be turned on',
  published: 'Shared',
  declined: 'Declined',
  withdrawn: 'Withdrawn',
  unpublished: 'No longer shared',
};

function busy(model: ModelSummary) {
  return model.state === 'downloading' || model.engine?.state === 'starting';
}

export const modelsQuery = queryOptions({
  queryKey: modelsKey,
  queryFn: () => answerOf(studioApi.GET('/api/models/models')),
  refetchInterval: (query) => (query.state.data?.models.some(busy) === true ? LIVE_REFRESH : false),
});

export function modelQuery(id: string) {
  return queryOptions({
    queryKey: [...modelsKey, id],
    queryFn: () => answerOf(studioApi.GET('/api/models/models/{id}', { params: { path: { id } } })),
    refetchInterval: (query) => {
      const found = query.state.data;
      return found !== undefined && (busy(found) || found.request?.state === 'copying') ? LIVE_REFRESH : false;
    },
  });
}

export async function addFromHub(name: string, repository: string, revision: string): Promise<string> {
  const body = { name, source: 'hugging_face' as const, repository, ...(revision.trim() === '' ? {} : { revision }) };
  return (await answerOf(studioApi.POST('/api/models/models', { body }))).id;
}

export function saveToken(token: string): Promise<void> {
  return completed(studioApi.PUT('/api/models/token', { body: { token } }));
}

export function forgetToken(): Promise<void> {
  return completed(studioApi.DELETE('/api/models/token'));
}

export interface Chosen {
  path: string;
  file: File;
}

export function chosenFiles(files: readonly File[]): Chosen[] {
  return files.map((file) => {
    const relative = file.webkitRelativePath === '' ? file.name : file.webkitRelativePath;
    const parts = relative.split('/');
    return { path: parts.length > 1 ? parts.slice(1).join('/') : relative, file };
  });
}

export interface Progress {
  sent: number;
  total: number;
}

async function sendPart(model: string, path: string, offset: number, part: Blob): Promise<number> {
  const address = `/api/models/models/${encodeURIComponent(model)}/files/${path
    .split('/')
    .map(encodeURIComponent)
    .join('/')}?offset=${String(offset)}`;
  const response = await fetch(`${window.location.origin}${address}`, {
    method: 'PUT',
    headers: { 'content-type': 'application/octet-stream' },
    body: part,
  });
  const body: unknown = await response.json().catch(() => undefined);
  if (!response.ok) {
    throw refusal(response, body);
  }
  return (body as { received: number }).received;
}

async function heldOf(model: string, path: string): Promise<number> {
  const detail = await answerOf(studioApi.GET('/api/models/models/{id}', { params: { path: { id: model } } }));
  return detail.files.find((file) => file.path === path)?.received ?? 0;
}

export async function sendFiles(
  model: string,
  chosen: readonly Chosen[],
  onProgress: (progress: Progress) => void,
): Promise<void> {
  const total = chosen.reduce((sum, each) => sum + each.file.size, 0);
  let done = 0;
  for (const { path, file } of chosen) {
    let offset = await heldOf(model, path);
    let tries = 0;
    while (offset < file.size) {
      try {
        offset = await sendPart(model, path, offset, file.slice(offset, offset + PART));
        tries = 0;
      } catch (error) {
        tries += 1;
        if (tries >= TRIES || !(error instanceof StudioApiError) || (error.status !== 409 && error.status < 500)) {
          throw error;
        }
        offset = await heldOf(model, path);
      }
      onProgress({ sent: done + offset, total });
    }
    done += file.size;
    onProgress({ sent: done, total });
  }
  await completed(studioApi.POST('/api/models/models/{id}/finish', { params: { path: { id: model } } }));
}

export async function addUpload(
  name: string,
  chosen: readonly Chosen[],
  onProgress: (progress: Progress) => void,
): Promise<string> {
  const files = chosen.map(({ path, file }) => ({ path, bytes: file.size }));
  const { id } = await answerOf(studioApi.POST('/api/models/models', { body: { name, source: 'upload', files } }));
  await sendFiles(id, chosen, onProgress);
  return id;
}

export function deleteModel(id: string): Promise<void> {
  return completed(studioApi.DELETE('/api/models/models/{id}', { params: { path: { id } } }));
}

export function retryDownload(id: string): Promise<void> {
  return completed(studioApi.POST('/api/models/models/{id}/retry', { params: { path: { id } } }));
}

export async function startEngine(id: string, booking: string): Promise<string> {
  return (
    await answerOf(studioApi.POST('/api/models/models/{id}/engine', { params: { path: { id } }, body: { booking } }))
  ).id;
}

export function stopEngine(id: string): Promise<void> {
  return completed(studioApi.POST('/api/models/engines/{id}/stop', { params: { path: { id } } }));
}

export async function askToShare(id: string, body: RequestDraft): Promise<string> {
  return (await answerOf(studioApi.POST('/api/models/models/{id}/requests', { params: { path: { id } }, body }))).id;
}

export async function shareNow(id: string, body: RequestDraft): Promise<void> {
  const request = await askToShare(id, body);
  await completed(studioApi.POST('/api/models/requests/{id}/approve', { params: { path: { id: request } } }));
}

export function servingLink(request: ModelRequest) {
  if (request.serve === null) {
    return null;
  }
  const query = new URLSearchParams({
    add: request.serve.tier,
    engine: request.serve.served_name,
    model_url: request.serve.model_url,
    served_name: request.serve.served_name,
  });
  return `/clusterops/serving?${query.toString()}`;
}

export function tooBig(needed: number | null, tier: number | null) {
  return needed !== null && tier !== null && needed > tier;
}

export function withdraw(id: string): Promise<void> {
  return completed(studioApi.POST('/api/models/requests/{id}/withdraw', { params: { path: { id } } }));
}

export async function tryModel(model: string, prompt: string): Promise<string> {
  const response = await fetch(new URL('/api/gateway/v1/chat/completions', window.location.origin), {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ model, messages: [{ role: 'user', content: prompt }], stream: false }),
  });
  const body: unknown = await response.json().catch(() => undefined);
  if (!response.ok) {
    throw refusal(response, body);
  }
  const answer = body as { choices?: { message?: { content?: string } }[] };
  return answer.choices?.[0]?.message?.content ?? '';
}

export function notebookExample(address: string, model: string) {
  return `from openai import OpenAI

client = OpenAI(
    base_url="${address}/api/gateway/v1",
    api_key="studio-key-...",
)
answer = client.chat.completions.create(
    model="${model}",
    messages=[{"role": "user", "content": "Say hello in one sentence."}],
)
print(answer.choices[0].message.content)`;
}
