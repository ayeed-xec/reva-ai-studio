import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];

export type CohortSummary = Schemas['CohortSummary'];
export type CohortRoster = Schemas['CohortRoster'];
export type CohortDraft = Schemas['CohortDraft'];
export type Enrolment = Schemas['Enrolment'];
export type FacultyMember = Schemas['FacultyMember'];
export type BatchTeacher = Schemas['BatchTeacher'];
export type RosterReport = Schemas['RosterReport'];
export type UserSummary = Schemas['UserSummary'];

export const usersQuery = queryOptions({
  queryKey: ['people', 'users'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/users'))).users,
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

export type RosterRoute = 'admin' | 'teaching';
export type TeacherRole = Schemas['BatchTeacher']['role'];
export type LabSummary = Schemas['LabSummary'];
export type LabDetail = Schemas['LabDetail'];

export function previewRoster(cohort: string, csv: string, route: RosterRoute): Promise<RosterReport> {
  const params = { path: { cohort } };
  return answerOf(
    route === 'admin'
      ? studioApi.POST('/api/people/cohorts/{cohort}/roster/preview', { params, body: { csv } })
      : studioApi.POST('/api/people/teaching/cohorts/{cohort}/roster/preview', { params, body: { csv } }),
  );
}

export function importRoster(cohort: string, csv: string, route: RosterRoute): Promise<RosterReport> {
  const params = { path: { cohort } };
  return answerOf(
    route === 'admin'
      ? studioApi.POST('/api/people/cohorts/{cohort}/roster', { params, body: { csv } })
      : studioApi.POST('/api/people/teaching/cohorts/{cohort}/roster', { params, body: { csv } }),
  );
}

export function assignFaculty(cohort: string, faculty: string, role: TeacherRole, until: string | null): Promise<void> {
  return completed(
    studioApi.PUT('/api/people/cohorts/{cohort}/faculty/{faculty}', {
      params: { path: { cohort, faculty } },
      body: { role, until },
    }),
  );
}

export const labsQuery = queryOptions({
  queryKey: ['people', 'labs'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/labs/labs'))).labs,
});

export function labDetailQuery(lab: string) {
  return queryOptions({
    queryKey: ['people', 'labs', lab],
    queryFn: () => answerOf(studioApi.GET('/api/labs/labs/{lab}', { params: { path: { lab } } })),
  });
}

export function unassignFaculty(cohort: string, faculty: string): Promise<void> {
  return completed(
    studioApi.DELETE('/api/people/cohorts/{cohort}/faculty/{faculty}', { params: { path: { cohort, faculty } } }),
  );
}
