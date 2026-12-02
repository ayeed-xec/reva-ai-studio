import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type RunOptions = Schemas['FinetuneRunOptions'];
export type BookingOption = Schemas['FinetuneBookingOption'];
export type RunSummary = Schemas['FinetuneRunSummary'];
export type RunDetail = Schemas['FinetuneRunDetail'];
export type RunState = Schemas['FinetuneRunState'];
export type Template = Schemas['FinetuneTemplate'];
export type NewRun = Schemas['FinetuneNewRun'];
export type LoraRank = NewRun['lora_rank'];
export type MetricSample = Schemas['FinetuneMetricSample'];
export type Artefact = Schemas['FinetuneArtefact'];

const LIVE_REFRESH = 15 * 1000;

export const runsKey = ['finetune', 'runs'] as const;

export function isLive(state: RunState) {
  return state === 'starting' || state === 'running';
}

export const runsQuery = queryOptions({
  queryKey: runsKey,
  queryFn: () => answerOf(studioApi.GET('/api/finetune/runs')),
  refetchInterval: (query) => (query.state.data?.runs.some((run) => isLive(run.state)) ? LIVE_REFRESH : false),
});

export const runOptionsQuery = queryOptions({
  queryKey: ['finetune', 'run-options'],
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

export async function startRun(run: NewRun): Promise<string> {
  return (await answerOf(studioApi.POST('/api/finetune/runs', { body: run }))).id;
}

export function stopRun(id: string): Promise<void> {
  return completed(studioApi.POST('/api/finetune/runs/{id}/stop', { params: { path: { id } } }));
}
