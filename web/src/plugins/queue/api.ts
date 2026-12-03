import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Board = Schemas['QueueBoard'];
export type Job = Schemas['QueueJob'];
export type JobState = Schemas['QueueJobState'];
export type Window = Schemas['QueueWindow'];
export type WindowState = Schemas['QueueWindowState'];
export type WindowRequest = Schemas['QueueWindowRequest'];
export type WaitingList = Schemas['QueueWaitingList'];
export type NewJob = Schemas['QueueNewJob'];
export type NewWindow = Schemas['QueueNewWindow'];

const LIVE_REFRESH = 15 * 1000;

export const boardKey = ['queue', 'board'] as const;
export const windowRequestsKey = ['queue', 'window-requests'] as const;

export function isLive(state: JobState) {
  return state === 'waiting' || state === 'running';
}

export const boardQuery = queryOptions({
  queryKey: boardKey,
  queryFn: () => answerOf(studioApi.GET('/api/queue/board')),
  refetchInterval: (query) => (query.state.data?.jobs.some((job) => isLive(job.state)) ? LIVE_REFRESH : false),
});

export const waitingQuery = queryOptions({
  queryKey: ['queue', 'waiting'] as const,
  queryFn: () => answerOf(studioApi.GET('/api/queue/waiting')),
  refetchInterval: LIVE_REFRESH,
});

export const windowRequestsQuery = queryOptions({
  queryKey: windowRequestsKey,
  queryFn: () => answerOf(studioApi.GET('/api/queue/window-requests')),
});

export async function submitJob(job: NewJob): Promise<string> {
  return (await answerOf(studioApi.POST('/api/queue/jobs', { body: job }))).id;
}

export function stopJob(id: string): Promise<void> {
  return completed(studioApi.POST('/api/queue/jobs/{id}/stop', { params: { path: { id } } }));
}

export function resumeJob(id: string): Promise<void> {
  return completed(studioApi.POST('/api/queue/jobs/{id}/resume', { params: { path: { id } } }));
}

export async function requestWindow(window: NewWindow): Promise<string> {
  return (await answerOf(studioApi.POST('/api/queue/windows', { body: window }))).id;
}

export function decideWindow(id: string, approve: boolean): Promise<void> {
  const params = { params: { path: { id } } };
  return completed(
    approve
      ? studioApi.POST('/api/queue/window-requests/{id}/approve', params)
      : studioApi.POST('/api/queue/window-requests/{id}/decline', params),
  );
}
