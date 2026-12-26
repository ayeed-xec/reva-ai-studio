import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

export type Schemas = components['schemas'];

function indiaDay(offset: number) {
  return new Date(Date.now() + offset * 24 * 60 * 60 * 1000).toLocaleDateString('en-CA', { timeZone: STUDIO_TIME_ZONE });
}

function homeQuery<T>(name: string, fetch: () => Promise<T>) {
  return queryOptions({ queryKey: ['home', name], queryFn: fetch, retry: false });
}

export const homeQueries = {
  approvals: homeQuery('approvals', () => answerOf(studioApi.GET('/api/people/grants/approvals'))),
  gpus: homeQuery('gpus', () => answerOf(studioApi.GET('/api/monitoring/overview'))),
  alerts: homeQuery('alerts', () => answerOf(studioApi.GET('/api/monitoring/alerts'))),
  connections: homeQuery('connections', () => answerOf(studioApi.GET('/api/settings/connections'))),
  clusterChecks: homeQuery('cluster-checks', () => answerOf(studioApi.GET('/api/clusterops/monitoring/checks'))),
  trainingQueue: homeQuery('training-queue', () => answerOf(studioApi.GET('/api/queue/waiting'))),
  users: homeQuery('users', () => answerOf(studioApi.GET('/api/people/users'))),
  batches: homeQuery('batches', () => answerOf(studioApi.GET('/api/people/cohorts'))),
  authoredLabs: homeQuery('authored-labs', () => answerOf(studioApi.GET('/api/labs/labs'))),
  classSlots: homeQuery('class-slots', () => answerOf(studioApi.GET('/api/labs/class-slots'))),
  gradingQueue: homeQuery('grading-queue', () => answerOf(studioApi.GET('/api/grading/assignments'))),
  endorsements: homeQuery('endorsements', () => answerOf(studioApi.GET('/api/people/grants/endorsements'))),
  assignedLabs: homeQuery('assigned-labs', () => answerOf(studioApi.GET('/api/labs/assigned'))),
  myGrants: homeQuery('my-grants', () => answerOf(studioApi.GET('/api/people/grants/mine'))),
  myGrades: homeQuery('my-grades', () => answerOf(studioApi.GET('/api/grading/my/assignments'))),
  researchBoard: queryOptions({
    queryKey: ['booking', 'researcher', 'board'],
    queryFn: () => answerOf(studioApi.GET('/api/booking/researcher/board')),
    retry: false,
  }),
  myJobs: homeQuery('my-jobs', () => answerOf(studioApi.GET('/api/queue/board'))),
  myRuns: homeQuery('my-runs', () => answerOf(studioApi.GET('/api/finetune/runs'))),
  insights: homeQuery('insights', () =>
    answerOf(studioApi.GET('/api/insights/overview', { params: { query: { from: indiaDay(-6), to: indiaDay(0) } } })),
  ),
  backups: homeQuery('backups', () => answerOf(studioApi.GET('/api/admin/backups'))),
  mail: homeQuery('mail', () => answerOf(studioApi.GET('/api/notifications/preferences'))),
  signIn: homeQuery('sign-in', () => answerOf(studioApi.GET('/api/settings/sign-in'))),
  nextTurn: queryOptions({
    queryKey: ['home', 'next-turn'],
    queryFn: () => answerOf(studioApi.GET('/api/planner/me/next-turn')),
    retry: false,
    refetchInterval: 30_000,
    refetchOnWindowFocus: true,
  }),
  runOptions: homeQuery('run-options', () => answerOf(studioApi.GET('/api/finetune/run-options'))),
};
