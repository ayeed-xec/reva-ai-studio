import { queryOptions, useMutation, useQueryClient } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

export type NotebookPage = components['schemas']['NotebookPage'];

const WATCH_MS = 5000;

const notebookKey = (lab: string) => ['notebooks', lab] as const;

export function notebookQuery(lab: string) {
  return queryOptions({
    queryKey: notebookKey(lab),
    queryFn: () => answerOf(studioApi.GET('/api/notebooks/labs/{lab}', { params: { path: { lab } } })),
    refetchInterval: (query) => {
      const server = query.state.data?.server;
      return server === 'starting' || server === 'running' ? WATCH_MS : false;
    },
  });
}

export function useStartNotebook(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => answerOf(studioApi.POST('/api/notebooks/labs/{lab}/start', { params: { path: { lab } } })),
    onSuccess: (page) => {
      queryClient.setQueryData(notebookKey(lab), page);
    },
  });
}

export function useStopNotebook(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => completed(studioApi.POST('/api/notebooks/labs/{lab}/stop', { params: { path: { lab } } })),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: notebookKey(lab) }),
  });
}
