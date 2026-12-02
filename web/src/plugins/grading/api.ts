import { queryOptions, useMutation, useQueryClient } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Notebook = Schemas['Notebook'];
export type SubmissionState = Schemas['SubmissionState'];
export type GradingCheck = Schemas['GradingCheck'];
export type GradingScore = Schemas['GradingScore'];
export type MySubmission = Schemas['MySubmission'];
export type MyAssignment = Schemas['MyAssignment'];
export type MyResult = Schemas['MyResult'];
export type GradingAssignment = Schemas['GradingAssignment'];
export type GradingSetup = Schemas['GradingSetup'];
export type ReviewRow = Schemas['ReviewRow'];
export type GradedSubmission = Schemas['GradedSubmission'];

const WAITING_REFRESH_MS = 5000;

const mineKey = ['grading', 'mine'] as const;
const reviewKey = ['grading', 'review'] as const;

export const myAssignmentsQuery = queryOptions({
  queryKey: mineKey,
  queryFn: async () => (await answerOf(studioApi.GET('/api/grading/my/assignments'))).assignments,
});

export function myAssignmentQuery(assignment: string) {
  return queryOptions({
    queryKey: [...mineKey, assignment],
    queryFn: () =>
      answerOf(studioApi.GET('/api/grading/my/assignments/{assignment}', { params: { path: { assignment } } })),
    refetchInterval: (query) =>
      query.state.data?.submissions.some((submission) => submission.state === 'queued') === true
        ? WAITING_REFRESH_MS
        : false,
  });
}

export const gradingAssignmentsQuery = queryOptions({
  queryKey: [...reviewKey, 'assignments'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/grading/assignments'))).assignments,
});

export function reviewQuery(assignment: string) {
  return queryOptions({
    queryKey: [...reviewKey, 'assignment', assignment],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/grading/assignments/{assignment}/submissions', { params: { path: { assignment } } }),
      ),
  });
}

export function submissionQuery(submission: string) {
  return queryOptions({
    queryKey: [...reviewKey, 'submission', submission],
    queryFn: () =>
      answerOf(studioApi.GET('/api/grading/submissions/{submission}', { params: { path: { submission } } })),
  });
}

export function useSubmitNotebook(assignment: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (notebook: Notebook) =>
      answerOf(
        studioApi.POST('/api/grading/my/assignments/{assignment}/submissions', {
          params: { path: { assignment } },
          body: notebook,
        }),
      ),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: mineKey }),
  });
}

export function useSetUpGrading() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ assignment, setup }: { assignment: string; setup: GradingSetup }) =>
      answerOf(
        studioApi.PUT('/api/grading/assignments/{assignment}', { params: { path: { assignment } }, body: setup }),
      ),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: reviewKey }),
  });
}

export function useReleaseGrades(assignment: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () =>
      answerOf(studioApi.POST('/api/grading/assignments/{assignment}/release', { params: { path: { assignment } } })),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: reviewKey }),
  });
}

export function useOverrideScore(submission: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (change: Schemas['GradingOverride']) =>
      answerOf(
        studioApi.POST('/api/grading/submissions/{submission}/override', {
          params: { path: { submission } },
          body: change,
        }),
      ),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: reviewKey }),
  });
}

export function gradesCsvUrl(assignment: string) {
  return `/api/grading/assignments/${assignment}/grades.csv`;
}

export function executedNotebookUrl(submission: string, owner: 'student' | 'reviewer') {
  return owner === 'student'
    ? `/api/grading/my/submissions/${submission}/executed`
    : `/api/grading/submissions/${submission}/executed`;
}

export function isNotebook(value: unknown): value is Notebook {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && 'cells' in value;
}
