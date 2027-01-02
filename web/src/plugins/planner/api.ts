import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi, StudioApiError } from '../../api/client';
import type { components } from '../../api/schema';
import { formatDateTime } from '../../ui/formatDate';

type Schemas = components['schemas'];
export type LabRequest = Schemas['LabRequest'];
export type PlanPreview = Schemas['PlanPreview'];
export type Reservation = Schemas['Reservation'];
export type PersonalRequest = Schemas['PersonalRequest'];
export type BlockRequest = Schemas['BlockRequest'];
export type PlannerDecision = Schemas['PlannerDecision'];
export type PlannerAlternative = Schemas['PlannerAlternative'];

export type Cohort = Schemas['CohortSummary'];
export type Lab = Schemas['LabSummary'];

export const teachingCohortsQuery = queryOptions({
  queryKey: ['planner', 'cohorts'],
  queryFn: async () => {
    try {
      return (await answerOf(studioApi.GET('/api/people/teaching/cohorts'))).cohorts;
    } catch (refusal) {
      if (refusal instanceof StudioApiError && refusal.status === 403) {
        return (await answerOf(studioApi.GET('/api/people/cohorts'))).cohorts;
      }
      throw refusal;
    }
  },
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
      return `Another time: ${option.starts_at === undefined ? 'later' : formatDateTime(option.starts_at)}`;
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
  return new Date(`${local.slice(0, 16)}:00+05:30`).toISOString();
}

export function toLocal(at: string | number): string {
  return new Date(new Date(at).getTime() + 330 * 60_000).toISOString().slice(0, 16);
}

export function hasPassed(local: string): boolean {
  return Date.parse(toIso(local)) < Date.now();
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

export type GpuImportPreview = Schemas['PlannerGpuImportPreview'];
export type GpuImportRequest = Schemas['PlannerGpuImportRequest'];
export type GpuImportResult = Schemas['PlannerGpuImportResult'];

export function previewGpuImport(): Promise<GpuImportPreview> {
  return answerOf(studioApi.GET('/api/planner/gpus/import'));
}

export function applyGpuImport(request: GpuImportRequest): Promise<GpuImportResult> {
  return answerOf(studioApi.POST('/api/planner/gpus/import', { body: request }));
}
export type LiveClass = Schemas['PlannerLiveClass'];
export type LiveStudent = Schemas['PlannerLiveStudent'];
export type LiveMessage = Schemas['PlannerLiveMessage'];
export type ClassSummary = Schemas['PlannerClassSummary'];
export type Attendance = Schemas['PlannerAttendance'];
export type AttendanceRow = Schemas['PlannerAttendanceRow'];
export type AttendanceEntry = Schemas['PlannerAttendanceEntry'];
export type AttendanceRowAction = Schemas['PlannerAttendanceRowAction'];
export type AttendanceRowSeen = Schemas['PlannerAttendanceRowSeen'];
export type AttendanceRowsOutcome = Schemas['PlannerAttendanceRowsOutcome'];
export type PracticeSummary = Schemas['PlannerPracticeSummary'];

export const LIVE_EVERY_MS = 15_000;

export const liveClassesQuery = queryOptions({
  queryKey: ['planner', 'live'],
  queryFn: async () =>
    (await answerOf(studioApi.GET('/api/planner/live'))).classes,
});

export function liveClassQuery(id: string) {
  return queryOptions({
    queryKey: ['planner', 'live', id],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/planner/reservations/{id}/live', {
          params: { path: { id } },
        }),
      ),
    refetchInterval: LIVE_EVERY_MS,
  });
}

export function attendanceQuery(id: string) {
  return queryOptions({
    queryKey: ['planner', 'attendance', id],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/planner/reservations/{id}/attendance', {
          params: { path: { id } },
        }),
      ),
  });
}

export const practiceQuery = queryOptions({
  queryKey: ['planner', 'practice'],
  queryFn: () => answerOf(studioApi.GET('/api/planner/practice')),
});

export function myMessagesQuery(labId: string) {
  return queryOptions({
    queryKey: ['planner', 'messages', labId],
    queryFn: async () =>
      (
        await answerOf(
          studioApi.GET('/api/planner/messages', {
            params: { query: { labId } },
          }),
        )
      ).messages,
    refetchInterval: 30_000,
  });
}

export function sendMessage(
  id: string,
  studentId: string,
  body: string,
): Promise<LiveMessage> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/live/messages', {
      params: { path: { id } },
      body: { studentId, body },
    }),
  );
}

export function swapTurns(
  id: string,
  firstStudentId: string,
  secondStudentId: string,
): Promise<void> {
  return completed(
    studioApi.POST('/api/planner/reservations/{id}/live/swap', {
      params: { path: { id } },
      body: { firstStudentId, secondStudentId },
    }),
  );
}

export function extendTurn(
  id: string,
  studentId: string,
  minutes: number,
): Promise<{ endsAt: string }> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/live/extend', {
      params: { path: { id } },
      body: { studentId, minutes },
    }),
  );
}

export function giveSpareMinutes(
  id: string,
  studentId: string,
  minutes: number,
): Promise<{ endsAt: string }> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/live/spare', {
      params: { path: { id } },
      body: { studentId, minutes },
    }),
  );
}

export function saveAttendance(
  id: string,
  entries: AttendanceEntry[],
  confirm: boolean,
): Promise<Attendance> {
  return answerOf(
    studioApi.PUT('/api/planner/reservations/{id}/attendance', {
      params: { path: { id } },
      body: { entries, confirm },
    }),
  );
}

export const liveStatusLabels: Record<LiveStudent['status'], string> = {
  not_joined: 'Not joined',
  on_cpu: 'On CPU',
  on_gpu: 'On GPU',
  waiting: 'Waiting',
  stuck: 'Stuck',
  finished: 'Finished',
};

export type PlanOverrides = Schemas['PlannerPlanOverrides'];
export type LabPlan = Schemas['PlannerLabPlan'];
export type PlanRow = Schemas['PlannerPlanRow'];

export function labPlanQuery(id: string) {
  return queryOptions({
    queryKey: ['planner', 'plan', id],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/planner/reservations/{id}/plan', {
          params: { path: { id } },
        }),
      ),
  });
}

export function previewLabPlan(id: string, overrides: PlanOverrides): Promise<LabPlan> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/plan/preview', {
      params: { path: { id } },
      body: overrides,
    }),
  );
}

export function saveLabPlan(id: string, overrides: PlanOverrides): Promise<LabPlan> {
  return answerOf(
    studioApi.PUT('/api/planner/reservations/{id}/plan', {
      params: { path: { id } },
      body: overrides,
    }),
  );
}

export function markAttendanceRows(
  id: string,
  action: AttendanceRowAction,
  rows: AttendanceRowSeen[],
): Promise<AttendanceRowsOutcome> {
  return answerOf(
    studioApi.POST('/api/planner/reservations/{id}/attendance/rows', {
      params: { path: { id } },
      body: { action, rows },
    }),
  );
}
