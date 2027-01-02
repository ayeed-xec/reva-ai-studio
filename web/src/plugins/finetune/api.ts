import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { formatClock } from '../../ui/formatDate';

type Schemas = components['schemas'];
export type RunOptions = Schemas['FinetuneRunOptions'];
export type BookingOption = Schemas['FinetuneBookingOption'];
export type RunSummary = Schemas['FinetuneRunSummary'];
export type RunDetail = Schemas['FinetuneRunDetail'];
export type RunState = Schemas['FinetuneRunState'];
export type Template = Schemas['FinetuneTemplate'];
export type Engine = Schemas['FinetuneEngine'];
export type DataRecipe = Schemas['FinetuneDataRecipe'];
export type AidaptivOption = Schemas['FinetuneAidaptivOption'];
export type NewRun = Schemas['FinetuneNewRun'];
export type LoraRank = NewRun['lora_rank'];
export type MetricSample = Schemas['FinetuneMetricSample'];
export type Artefact = Schemas['FinetuneArtefact'];
export type ClassOptions = Schemas['FinetuneClassOptions'];
export type ClassRun = Schemas['FinetuneClassRun'];
export type Dataset = Schemas['FinetuneDataset'];
export type LabWindow = Schemas['FinetuneLabWindow'];
export type RunReport = Schemas['FinetuneRunReport'];
export type QueuePlace = Schemas['FinetuneQueuePlace'];

const LIVE_REFRESH = 15 * 1000;

export const runsKey = ['finetune', 'runs'] as const;
export const optionsKey = ['finetune', 'run-options'] as const;
export const labWindowsKey = ['finetune', 'lab-windows'] as const;

export function isLive(state: RunState) {
  return state === 'waiting' || state === 'starting' || state === 'running';
}

export const runsQuery = queryOptions({
  queryKey: runsKey,
  queryFn: () => answerOf(studioApi.GET('/api/finetune/runs')),
  refetchInterval: (query) => (query.state.data?.runs.some((run) => isLive(run.state)) ? LIVE_REFRESH : false),
});

export const runOptionsQuery = queryOptions({
  queryKey: optionsKey,
  queryFn: () => answerOf(studioApi.GET('/api/finetune/run-options')),
});

export function runQuery(id: string) {
  return queryOptions({
    queryKey: [...runsKey, id],
    queryFn: () => answerOf(studioApi.GET('/api/finetune/runs/{id}', { params: { path: { id } } })),
    refetchInterval: (query) => {
      const state = query.state.data?.state;
      return state !== undefined && isLive(state) ? LIVE_REFRESH : false;
    },
  });
}

export const labWindowsQuery = queryOptions({
  queryKey: labWindowsKey,
  queryFn: () => answerOf(studioApi.GET('/api/finetune/lab-windows')),
});

export function taughtBatchesQuery(everyBatch: boolean) {
  return queryOptions({
    queryKey: ['finetune', 'taught-batches', everyBatch],
    queryFn: () => answerOf(studioApi.GET(everyBatch ? '/api/people/cohorts' : '/api/people/teaching/cohorts')),
  });
}

export async function startRun(run: NewRun): Promise<string> {
  return (await answerOf(studioApi.POST('/api/finetune/runs', { body: run }))).id;
}

export async function submitClassRun(run: ClassRun): Promise<string> {
  return (await answerOf(studioApi.POST('/api/finetune/class-runs', { body: run }))).id;
}

export async function uploadDataset(name: string, content: string): Promise<string> {
  return (await answerOf(studioApi.POST('/api/finetune/datasets', { body: { name, content } }))).id;
}

export async function openLabWindow(batchId: string, minutes: number): Promise<string> {
  return (await answerOf(studioApi.POST('/api/finetune/lab-windows', { body: { batch_id: batchId, minutes } }))).id;
}

export function closeLabWindow(id: string): Promise<void> {
  return completed(studioApi.POST('/api/finetune/lab-windows/{id}/close', { params: { path: { id } } }));
}

export function stopRun(id: string): Promise<void> {
  return completed(studioApi.POST('/api/finetune/runs/{id}/stop', { params: { path: { id } } }));
}

export function gigabytes(mib: number) {
  return `${(mib / 1024).toFixed(1)} GB`;
}

export function clockTime(timestamp: string) {
  return formatClock(timestamp);
}

export const copiedDatasetsQuery = queryOptions({
  queryKey: ['finetune', 'copied-datasets'] as const,
  queryFn: async () => {
    const { datasets } = await answerOf(studioApi.GET('/api/datasets/datasets'));
    return datasets.flatMap(({ slug, name, version, hidden, aidaptiv }) =>
      aidaptiv.marked && !hidden && version !== null ? [{ name, path: `studio/${slug}/v${String(version)}` }] : [],
    );
  },
  retry: false,
});
