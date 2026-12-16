import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type LabRequest = Schemas['LabRequest'];
export type PlanPreview = Schemas['PlanPreview'];
export type Reservation = Schemas['Reservation'];
export type PersonalRequest = Schemas['PersonalRequest'];
export type BlockRequest = Schemas['BlockRequest'];
export type PlannerDecision = Schemas['PlannerDecision'];
export type PlannerAlternative = Schemas['PlannerAlternative'];

export const teachingCohortsQuery = queryOptions({
  queryKey: ['planner', 'cohorts'],
  queryFn: async () =>
    (await answerOf(studioApi.GET('/api/people/teaching/cohorts'))).cohorts,
});

export const publishedLabsQuery = queryOptions({
  queryKey: ['planner', 'labs'],
  queryFn: async () =>
    (await answerOf(studioApi.GET('/api/labs/labs'))).labs.filter(
      (lab) => lab.latest_published,
    ),
});

export function calendarQuery(from: string, to: string) {
  return queryOptions({
    queryKey: ['planner', 'calendar', from, to],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/planner/calendar', {
          params: { query: { from, to } },
        }),
      ),
  });
}

export function previewLab(request: LabRequest): Promise<PlanPreview> {
  return answerOf(studioApi.POST('/api/planner/preview', { body: request }));
}

export function bookLab(request: LabRequest): Promise<PlanPreview> {
  return answerOf(studioApi.POST('/api/planner/labs', { body: request }));
}

export function requestTime(request: PersonalRequest): Promise<Reservation> {
  return answerOf(studioApi.POST('/api/planner/requests', { body: request }));
}

export function blockTime(request: BlockRequest): Promise<Reservation> {
  return answerOf(studioApi.POST('/api/planner/blocks', { body: request }));
}

export function decide(
  id: string,
  approve: boolean,
  reason: string,
): Promise<Reservation> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/decide', {
      params: { path: { id } },
      body: { approve, reason, overrideBlocks: false },
    }),
  );
}

export function cancelReservation(
  id: string,
  reason: string,
): Promise<Reservation> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/cancel', {
      params: { path: { id } },
      body: { reason },
    }),
  );
}

export function describeAlternative(option: PlannerAlternative): string {
  switch (option.kind) {
    case 'other_time':
      return `Another time: ${option.starts_at === undefined ? 'later' : new Date(option.starts_at).toLocaleString()}`;
    case 'longer_lab':
      return `A longer lab of ${String(option.minutes ?? 0)} minutes`;
    case 'smaller_groups':
      return `Smaller groups of ${String(option.students_per_share ?? 1)} students a share`;
    case 'ask_admin':
      return 'Ask an administrator';
  }
}

export function describeDecision(decision: PlannerDecision): string {
  switch (decision.outcome) {
    case 'approved':
      return 'Approved automatically';
    case 'needs_admin':
      return `Waits for an administrator: ${decision.reason ?? ''}`;
    case 'alternatives':
      return 'This time does not fit. Choose one of these instead:';
  }
}

export const stateLabels: Record<Reservation['state'], string> = {
  requested: 'Waiting for approval',
  confirmed: 'Confirmed',
  declined: 'Declined',
  cancelled: 'Cancelled',
  finished: 'Finished',
};

export const kindLabels: Record<Reservation['kind'], string> = {
  block: 'Blocked',
  lab: 'Lab',
  catch_up: 'Catch-up',
  practice: 'Practice',
  personal: 'Personal use',
};

export function toIso(local: string): string {
  return new Date(local).toISOString();
}

export type PlannerSettings = Schemas['PlannerSettings'];
export type ApprovalRule = Schemas['ApprovalRule'];
export type PlannerGpu = Schemas['PlannerGpu'];
export type PlannerGpuForm = Schemas['PlannerGpuForm'];
export type PlannerShareChange = Schemas['PlannerShareChange'];

export const plannerSettingsQuery = queryOptions({
  queryKey: ['planner', 'settings'],
  queryFn: () => answerOf(studioApi.GET('/api/planner/settings')),
});

export const approvalRulesQuery = queryOptions({
  queryKey: ['planner', 'approval-rules'],
  queryFn: () => answerOf(studioApi.GET('/api/planner/approval-rules')),
});

export const gpusQuery = queryOptions({
  queryKey: ['planner', 'gpus'],
  queryFn: () => answerOf(studioApi.GET('/api/planner/gpus')),
});

export function savePlannerSettings(settings: PlannerSettings): Promise<PlannerSettings> {
  return answerOf(studioApi.PUT('/api/planner/settings', { body: settings }));
}

export function saveApprovalRules(rules: ApprovalRule[]): Promise<ApprovalRule[]> {
  return answerOf(studioApi.PUT('/api/planner/approval-rules', { body: rules }));
}

export function addGpu(form: PlannerGpuForm): Promise<PlannerGpu> {
  return answerOf(studioApi.POST('/api/planner/gpus', { body: form }));
}

export function editGpu(form: PlannerGpuForm): Promise<PlannerGpu> {
  return answerOf(
    studioApi.PUT('/api/planner/gpus/{id}', { params: { path: { id: form.id } }, body: form }),
  );
}

export function regenerateShares(id: string, change: PlannerShareChange): Promise<PlannerGpu> {
  return answerOf(
    studioApi.POST('/api/planner/gpus/{id}/shares', { params: { path: { id } }, body: change }),
  );
}

export function changeShare(id: string, change: PlannerShareChange): Promise<PlannerGpu> {
  return answerOf(
    studioApi.PUT('/api/planner/shares/{id}', { params: { path: { id } }, body: change }),
  );
}
