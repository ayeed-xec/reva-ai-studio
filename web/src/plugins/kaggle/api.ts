import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type KaggleAccount = Schemas['KaggleAccount'];
export type KaggleDataset = Schemas['KaggleDataset'];
export type KaggleSearch = Schemas['KaggleSearch'];
export type KaggleImport = Schemas['KaggleImport'];
export type KaggleRun = Schemas['KaggleRun'];
export type KaggleOutputFile = Schemas['KaggleOutputFile'];

const LIVE_REFRESH = 5 * 1000;
const GIB = 1024 ** 3;
const MIB = 1024 ** 2;
const KIB = 1024;

export const libraryKey = ['datasets'] as const;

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
const RUN_REFRESH = 20 * 1000;

export const kaggleKey = ['kaggle'] as const;
export const accountKey = [...kaggleKey, 'account'] as const;
export const importsKey = [...kaggleKey, 'imports'] as const;
export const runsKey = [...kaggleKey, 'runs'] as const;

export const accountQuery = queryOptions({
  queryKey: accountKey,
  queryFn: () => answerOf(studioApi.GET('/api/kaggle/account')),
});

export function searchQuery(search: string) {
  return queryOptions({
    queryKey: [...kaggleKey, 'search', search],
    queryFn: () => answerOf(studioApi.GET('/api/kaggle/datasets', { params: { query: { search } } })),
    enabled: search.trim() !== '',
    retry: false,
  });
}

function working(entry: KaggleImport) {
  return entry.status !== 'done' && entry.status !== 'failed';
}

export const kaggleImportsQuery = queryOptions({
  queryKey: importsKey,
  queryFn: async () => (await answerOf(studioApi.GET('/api/kaggle/imports'))).imports,
  refetchInterval: (query) => (query.state.data?.some(working) ? LIVE_REFRESH : false),
});

function busy(run: KaggleRun) {
  return !run.finished || run.output.status === 'waiting' || run.output.status === 'pulling';
}

export function runsQuery(lab: string) {
  return queryOptions({
    queryKey: [...runsKey, lab],
    queryFn: async () => (await answerOf(studioApi.GET('/api/kaggle/runs', { params: { query: { lab } } }))).runs,
    refetchInterval: (query) => (query.state.data?.some(busy) ? RUN_REFRESH : false),
  });
}

export function connectKaggle(username: string, key: string) {
  return answerOf(studioApi.PUT('/api/kaggle/account', { body: { username, key } }));
}

export function disconnectKaggle() {
  return completed(studioApi.DELETE('/api/kaggle/account'));
}

export function importFromKaggle(reference: string, addToNotebook: boolean) {
  return answerOf(studioApi.POST('/api/kaggle/imports', { body: { reference, add_to_notebook: addToNotebook } }));
}

export interface RunAsk {
  lab: string;
  notebook: string | null;
  sources: readonly string[];
  gpu: boolean;
  internet: boolean;
}

export function runOnKaggle(ask: RunAsk) {
  return answerOf(
    studioApi.POST('/api/kaggle/runs', {
      body: {
        lab_id: ask.lab,
        notebook: ask.notebook,
        sources: [...ask.sources],
        gpu: ask.gpu,
        internet: ask.internet,
        understood: true,
      },
    }),
  );
}

export function pullOutput(run: string) {
  return answerOf(studioApi.POST('/api/kaggle/runs/{id}/output', { params: { path: { id: run } } }));
}

export async function outputFiles(run: string) {
  return answerOf(studioApi.GET('/api/kaggle/runs/{id}/output', { params: { path: { id: run } } }));
}

export async function outputBytes(run: string, path: string): Promise<Uint8Array> {
  const address = `/api/kaggle/runs/${encodeURIComponent(run)}/output/${path.split('/').map(encodeURIComponent).join('/')}`;
  const response = await fetch(address, { credentials: 'same-origin' });
  if (!response.ok) {
    throw refusal(response, await response.json().catch(() => undefined));
  }
  return new Uint8Array(await response.arrayBuffer());
}

export interface KaggleFile {
  username: string;
  key: string;
}

export function readKaggleJson(text: string): KaggleFile | null {
  try {
    const parsed: unknown = JSON.parse(text);
    if (typeof parsed === 'object' && parsed !== null && 'username' in parsed && 'key' in parsed) {
      const { username, key } = parsed;
      if (typeof username === 'string' && typeof key === 'string') {
        return { username: username.trim(), key: key.trim() };
      }
    }
  } catch {
    return null;
  }
  return null;
}
