import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];

export type CohortSummary = Schemas['CohortSummary'];
export type CohortRoster = Schemas['CohortRoster'];
export type CohortDraft = Schemas['CohortDraft'];
export type Enrolment = Schemas['Enrolment'];
export type FacultyMember = Schemas['FacultyMember'];
export type RosterReport = Schemas['RosterReport'];
export type Role = Schemas['Role'];
export type UserSummary = Schemas['UserSummary'];

export const usersQuery = queryOptions({
  queryKey: ['people', 'users'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/users'))).users,
});

export const rolesQuery = queryOptions({
  queryKey: ['people', 'roles'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/roles'))).roles,
  staleTime: Infinity,
});

export const facultyQuery = queryOptions({
  queryKey: ['people', 'faculty'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/faculty'))).faculty,
});

export const cohortsQuery = queryOptions({
  queryKey: ['people', 'cohorts'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/cohorts'))).cohorts,
});

export function cohortQuery(cohort: string) {
  return queryOptions({
    queryKey: ['people', 'cohorts', cohort],
    queryFn: () => answerOf(studioApi.GET('/api/people/cohorts/{cohort}', { params: { path: { cohort } } })),
  });
}

export const taughtCohortsQuery = queryOptions({
  queryKey: ['people', 'teaching'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/teaching/cohorts'))).cohorts,
});

export function taughtCohortQuery(cohort: string) {
  return queryOptions({
    queryKey: ['people', 'teaching', cohort],
    queryFn: () =>
      answerOf(studioApi.GET('/api/people/teaching/cohorts/{cohort}', { params: { path: { cohort } } })),
  });
}

export function createCohort(draft: CohortDraft): Promise<CohortSummary> {
  return answerOf(studioApi.POST('/api/people/cohorts', { body: draft }));
}

export function previewRoster(cohort: string, csv: string): Promise<RosterReport> {
  return answerOf(
    studioApi.POST('/api/people/cohorts/{cohort}/roster/preview', { params: { path: { cohort } }, body: { csv } }),
  );
}

export function importRoster(cohort: string, csv: string): Promise<RosterReport> {
  return answerOf(studioApi.POST('/api/people/cohorts/{cohort}/roster', { params: { path: { cohort } }, body: { csv } }));
}

export function assignFaculty(cohort: string, faculty: string): Promise<void> {
  return completed(studioApi.PUT('/api/people/cohorts/{cohort}/faculty/{faculty}', { params: { path: { cohort, faculty } } }));
}

export function unassignFaculty(cohort: string, faculty: string): Promise<void> {
  return completed(
    studioApi.DELETE('/api/people/cohorts/{cohort}/faculty/{faculty}', { params: { path: { cohort, faculty } } }),
  );
}
