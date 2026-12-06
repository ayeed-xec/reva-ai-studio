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

export type NotebookRuntime = 'browser' | 'gpu';
export type RuntimeOffer = components['schemas']['NotebookRuntimeOffer'];
type SubmittedNotebook = components['schemas']['Notebook'];

export function useStartNotebook(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (runtime?: NotebookRuntime) =>
      answerOf(
        studioApi.POST('/api/notebooks/labs/{lab}/start', {
          params: { path: { lab } },
          body: runtime === undefined ? {} : { runtime },
        }),
      ),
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

export type NotebookVersion = components['schemas']['NotebookVersion'];
export type NotebookVersionList = components['schemas']['NotebookVersionList'];
export type NotebookVersionPage = components['schemas']['NotebookVersionPage'];
export type NotebookVersionComparison = components['schemas']['NotebookVersionComparison'];
export type NotebookCell = components['schemas']['NotebookCell'];
export type NotebookCellChange = components['schemas']['NotebookCellChange'];
export type NotebookDiffLine = components['schemas']['NotebookDiffLine'];
export type RestoredNotebookVersion = components['schemas']['RestoredNotebookVersion'];

const versionsKey = (lab: string) => ['notebooks', lab, 'versions'] as const;

export function versionsQuery(lab: string) {
  return queryOptions({
    queryKey: versionsKey(lab),
    queryFn: () => answerOf(studioApi.GET('/api/notebooks/labs/{lab}/versions', { params: { path: { lab } } })),
  });
}

export function versionQuery(lab: string, version: string) {
  return queryOptions({
    queryKey: [...versionsKey(lab), version] as const,
    queryFn: () =>
      answerOf(studioApi.GET('/api/notebooks/labs/{lab}/versions/{version}', { params: { path: { lab, version } } })),
  });
}

export function comparisonQuery(lab: string, older: string, newer: string) {
  return queryOptions({
    queryKey: [...versionsKey(lab), 'compare', older, newer] as const,
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/notebooks/labs/{lab}/versions/compare', {
          params: { path: { lab }, query: { older, newer } },
        }),
      ),
  });
}

export function studentVersionsQuery(lab: string, student: string) {
  return queryOptions({
    queryKey: ['notebooks', lab, 'students', student] as const,
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/notebooks/labs/{lab}/students/{student}/versions', { params: { path: { lab, student } } }),
      ),
  });
}

export function studentVersionQuery(lab: string, student: string, version: string) {
  return queryOptions({
    queryKey: ['notebooks', lab, 'students', student, version] as const,
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/notebooks/labs/{lab}/students/{student}/versions/{version}', {
          params: { path: { lab, student, version } },
        }),
      ),
  });
}

export interface SavingVersion {
  note: string;
  notebook: string | null;
}

export function useSaveVersion(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (body: SavingVersion) =>
      answerOf(studioApi.POST('/api/notebooks/labs/{lab}/versions', { params: { path: { lab } }, body })),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: versionsKey(lab) }),
  });
}

export interface RestoringVersion {
  version: string;
  notebook: string | null;
}

export function useRestoreVersion(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ version, notebook }: RestoringVersion) =>
      answerOf(
        studioApi.POST('/api/notebooks/labs/{lab}/versions/{version}/restore', {
          params: { path: { lab, version } },
          body: { notebook },
        }),
      ),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: versionsKey(lab) }),
  });
}

export function stopWithNotebook(lab: string, notebook: string | null) {
  return completed(
    studioApi.POST('/api/notebooks/labs/{lab}/stop', { params: { path: { lab } }, body: { notebook } }),
  );
}

export type MyNotebook = components['schemas']['MyNotebook'];

export const myNotebooksQuery = queryOptions({
  queryKey: ['notebooks', 'mine'] as const,
  queryFn: () => answerOf(studioApi.GET('/api/notebooks/mine')),
});

export function isSubmittable(value: unknown): value is SubmittedNotebook {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && 'cells' in value;
}

export function useSubmitSavedNotebook(assignment: string | null) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (notebook: SubmittedNotebook) => {
      if (assignment === null) {
        throw new Error('This lab is not set up for grading yet.');
      }
      return answerOf(
        studioApi.POST('/api/grading/my/assignments/{assignment}/submissions', {
          params: { path: { assignment } },
          body: notebook,
        }),
      );
    },
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['grading'] }),
  });
}
