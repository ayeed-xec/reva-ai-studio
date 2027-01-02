import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, StudioApiError, studioApi } from '../../api/client';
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
    queryFn: () => answerOf(studioApi.GET('/api/people/teaching/cohorts/{cohort}', { params: { path: { cohort } } })),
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

export function removeStudent(cohort: string, rollNumber: string, route: RosterRoute): Promise<void> {
  const params = { path: { cohort, roll_number: rollNumber } };
  return completed(
    route === 'admin'
      ? studioApi.DELETE('/api/people/cohorts/{cohort}/students/{roll_number}', { params })
      : studioApi.DELETE('/api/people/teaching/cohorts/{cohort}/students/{roll_number}', { params }),
  );
}

export type ComputeRequest = Schemas['ComputeRequest'];
export type MyGrants = Schemas['MyGrants'];
export type ComputeRequestDraft = Schemas['ComputeRequestDraft'];
export type ComputeApproval = Schemas['ComputeApproval'];

export const myGrantsQuery = queryOptions({
  queryKey: ['people', 'grants', 'mine'],
  queryFn: () => answerOf(studioApi.GET('/api/people/grants/mine')),
});

export const endorsementsQuery = queryOptions({
  queryKey: ['people', 'grants', 'endorsements'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/grants/endorsements'))).requests,
});

export const approvalsQuery = queryOptions({
  queryKey: ['people', 'grants', 'approvals'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/grants/approvals'))).requests,
});

export function submitGrantRequest(draft: ComputeRequestDraft): Promise<ComputeRequest> {
  return answerOf(studioApi.POST('/api/people/grants/requests', { body: draft }));
}

export function endorseGrantRequest(request: string): Promise<ComputeRequest> {
  return answerOf(studioApi.POST('/api/people/grants/requests/{request}/endorse', { params: { path: { request } } }));
}

export function approveGrantRequest(request: string, approval: ComputeApproval): Promise<ComputeRequest> {
  return answerOf(
    studioApi.POST('/api/people/grants/requests/{request}/approve', { params: { path: { request } }, body: approval }),
  );
}

export function declineGrantRequest(request: string, note: string | null): Promise<ComputeRequest> {
  return answerOf(
    studioApi.POST('/api/people/grants/requests/{request}/decline', { params: { path: { request } }, body: { note } }),
  );
}

export type StudioRole = Schemas['AccessRole'];
export type ClusterAccount = Schemas['ClusterAccount'];
export type ClusterActionRecord = Schemas['ClusterActionRecord'];
export type WindowRequest = Schemas['QueueWindowRequest'];

export const studioRolesQuery = queryOptions({
  queryKey: ['people', 'roles'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/access/roles'))).roles,
  staleTime: 60 * 1000,
});

export const keyHoldersQuery = queryOptions({
  queryKey: ['people', 'key-holders'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/gateway/access-keys/holders'))).users,
});

export const clusterAccountsQuery = queryOptions({
  queryKey: ['people', 'cluster-accounts'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/access/accounts'))).accounts,
  retry: false,
});

export async function addPerson(person: Schemas['NewPerson']): Promise<string> {
  return (await answerOf(studioApi.POST('/api/people/users', { body: person }))).id;
}

export async function setSignIn(user: string, disabled: boolean): Promise<void> {
  const viaCluster = await studioApi.PUT('/api/clusterops/access/accounts/{user}/sign-in', {
    params: { path: { user } },
    body: { disabled },
  });
  if (viaCluster.response.status !== 404) {
    return completed(Promise.resolve(viaCluster));
  }
  return completed(
    studioApi.PUT('/api/people/users/{user}/disabled', {
      params: { path: { user } },
      body: { disabled },
    }),
  );
}

export async function setClusterAccess(user: string, on: boolean): Promise<ClusterActionRecord> {
  const record = await answerOf(
    studioApi.PUT('/api/clusterops/access/accounts/{user}', { params: { path: { user } }, body: { on } }),
  );
  if (record.outcome === 'failed') {
    throw new Error(record.detail);
  }
  return record;
}

export type RoleChanged = Schemas['ClusterAccountRoleChanged'];

export function changeRole(user: string, role: string): Promise<RoleChanged> {
  return answerOf(
    studioApi.PUT('/api/clusterops/access/accounts/{user}/role', { params: { path: { user } }, body: { role } }),
  );
}

export const windowRequestsKey = ['people', 'window-requests'] as const;

export const windowRequestsQuery = queryOptions({
  queryKey: windowRequestsKey,
  queryFn: () => answerOf(studioApi.GET('/api/queue/window-requests')),
});

export function decideWindow(id: string, approve: boolean): Promise<void> {
  const params = { params: { path: { id } } };
  return completed(
    approve
      ? studioApi.POST('/api/queue/window-requests/{id}/approve', params)
      : studioApi.POST('/api/queue/window-requests/{id}/decline', params),
  );
}

export type StorageRequest = Schemas['DatasetStorageRequest'];

export const storageRequestsKey = ['people', 'storage-requests'] as const;

export const storageRequestsQuery = queryOptions({
  queryKey: storageRequestsKey,
  queryFn: async () =>
    (await answerOf(studioApi.GET('/api/datasets/requests'))).requests.filter(
      (request) => request.status === 'pending',
    ),
});

export function decideStorage(id: string, approve: boolean): Promise<void> {
  const options = { params: { path: { id } }, body: {} };
  return completed(
    approve
      ? studioApi.POST('/api/datasets/requests/{id}/approve', options)
      : studioApi.POST('/api/datasets/requests/{id}/decline', options),
  );
}

export type ModelReview = components['schemas']['OwnModelReviewItem'];

export const modelRequestsKey = ['people', 'model-requests'] as const;

export const modelRequestsQuery = queryOptions({
  queryKey: modelRequestsKey,
  queryFn: async () => (await answerOf(studioApi.GET('/api/models/requests'))).requests,
  retry: (failures, error) => !(error instanceof StudioApiError && error.status === 404) && failures < 3,
  refetchInterval: (query) =>
    query.state.data?.some((request) => request.state === 'copying' || request.state === 'approved') ? 5000 : false,
});

export function approveModel(id: string): Promise<void> {
  return completed(studioApi.POST('/api/models/requests/{id}/approve', { params: { path: { id } } }));
}

export function declineModel(id: string, note: string): Promise<void> {
  return completed(studioApi.POST('/api/models/requests/{id}/decline', { params: { path: { id } }, body: { note } }));
}

export function unpublishModel(id: string, note: string): Promise<void> {
  return completed(studioApi.POST('/api/models/requests/{id}/unpublish', { params: { path: { id } }, body: { note } }));
}

export function servingLink(request: ModelReview) {
  if (request.serve === null) {
    return null;
  }
  const query = new URLSearchParams({
    add: request.serve.tier,
    engine: request.serve.served_name,
    model_url: request.serve.model_url,
    served_name: request.serve.served_name,
  });
  return `/clusterops/serving?${query.toString()}`;
}

export type BatchRequest = Schemas['BatchRequest'];

export const batchRequestsQuery = queryOptions({
  queryKey: ['people', 'batch-requests', 'open'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/batch-requests/open'))).requests,
});

export async function decideBatchRequest(request: string, added: boolean) {
  return (
    await answerOf(
      studioApi.POST('/api/people/batch-requests/{request}/decide', {
        params: { path: { request } },
        body: { added },
      }),
    )
  ).requests;
}

export const bookableSizesQuery = queryOptions({
  queryKey: ['booking', 'sizes'],
  queryFn: () => answerOf(studioApi.GET('/api/booking/sizes')),
  staleTime: 5 * 60 * 1000,
});

export type StaffDetails = Schemas['StaffDetails'];

export function staffDetailsQuery(user: string | null) {
  return queryOptions({
    queryKey: ['people', 'staff-details', user ?? 'me'],
    queryFn: () =>
      user === null
        ? answerOf(studioApi.GET('/api/people/me/staff-details'))
        : answerOf(studioApi.GET('/api/people/users/{user}/staff-details', { params: { path: { user } } })),
  });
}

export function saveStaffDetails(user: string | null, details: StaffDetails) {
  return user === null
    ? answerOf(studioApi.PUT('/api/people/me/staff-details', { body: details }))
    : answerOf(studioApi.PUT('/api/people/users/{user}/staff-details', { params: { path: { user } }, body: details }));
}
