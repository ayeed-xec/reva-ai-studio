import { queryOptions, skipToken, useQuery } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { useShellNav } from '../../shell/useShellNav';

type Schemas = components['schemas'];
export type Rung = Schemas['LabRung'];
export type Runtime = Schemas['LabRuntime'];
export type Manifest = Schemas['LabManifest'];
export type ClassSlot = Schemas['ClassSlot'];
export type NewClassSlot = Schemas['NewClassSlot'];
export type NewLab = Schemas['NewLab'];
export type NewLabAssignment = Schemas['NewLabAssignment'];
export type LabDetail = Schemas['LabDetail'];
export type LabVersion = Schemas['LabVersion'];
export type LabAssignment = Schemas['LabAssignment'];
export type LabCapacity = Schemas['LabCapacity'];
export type AssignedLab = Schemas['AssignedLab'];
export type LiveClass = Schemas['LiveClass'];
export type LiveStudent = Schemas['LiveStudent'];

export const myLabsQuery = queryOptions({
  queryKey: ['labs', 'mine'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/labs/labs'))).labs,
});

export function labQuery(lab: string) {
  return queryOptions({
    queryKey: ['labs', 'lab', lab],
    queryFn: () => answerOf(studioApi.GET('/api/labs/labs/{lab}', { params: { path: { lab } } })),
  });
}

export const classSlotsQuery = queryOptions({
  queryKey: ['labs', 'class-slots'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/labs/class-slots'))).class_slots,
});

export function capacityQuery(lab: string, version: number, classSlot: string | null, needed: boolean) {
  return queryOptions({
    queryKey: ['labs', 'capacity', lab, version, classSlot],
    queryFn: needed
      ? () =>
          answerOf(
            studioApi.GET('/api/labs/labs/{lab}/versions/{version}/capacity', {
              params: { path: { lab, version }, query: classSlot === null ? {} : { class_slot: classSlot } },
            }),
          )
      : skipToken,
  });
}

export const assignedLabsQuery = queryOptions({
  queryKey: ['labs', 'assigned'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/labs/assigned'))).labs,
});

export function assignedLabQuery(assignment: string) {
  return queryOptions({
    queryKey: ['labs', 'assigned', assignment],
    queryFn: () =>
      answerOf(studioApi.GET('/api/labs/assigned/{assignment}', { params: { path: { assignment } } })),
  });
}

export function createLab(lab: NewLab) {
  return answerOf(studioApi.POST('/api/labs/labs', { body: lab }));
}

export function editManifest(lab: string, version: number, manifest: Manifest) {
  return completed(
    studioApi.PUT('/api/labs/labs/{lab}/versions/{version}/manifest', {
      params: { path: { lab, version } },
      body: manifest,
    }),
  );
}

export function startVersion(lab: string) {
  return answerOf(studioApi.POST('/api/labs/labs/{lab}/versions', { params: { path: { lab } } }));
}

export function removeFile(lab: string, version: number, name: string) {
  return completed(
    studioApi.DELETE('/api/labs/labs/{lab}/versions/{version}/files/{name}', {
      params: { path: { lab, version, name } },
    }),
  );
}

export function filePath(lab: string, version: number, name: string) {
  return `/api/labs/labs/${lab}/versions/${String(version)}/files/${encodeURIComponent(name)}`;
}

export function assignedFilePath(assignment: string, name: string) {
  return `/api/labs/assigned/${assignment}/files/${encodeURIComponent(name)}`;
}

export async function uploadFile(lab: string, version: number, file: File): Promise<void> {
  const response = await fetch(new URL(filePath(lab, version, file.name), window.location.origin), {
    method: 'PUT',
    headers: { 'content-type': 'application/octet-stream' },
    body: file,
  });
  if (!response.ok) {
    const body: unknown = await response.json().catch(() => undefined);
    throw refusal(response, body);
  }
}

export function createClassSlot(slot: NewClassSlot) {
  return answerOf(studioApi.POST('/api/labs/class-slots', { body: slot }));
}

export type LabTeamMember = Schemas['LabTeamMember'];
export type LabTeamRole = Schemas['LabTeamRole'];
export type LabSummary = Schemas['LabSummary'];
export type Teacher = Schemas['FacultyMember'];
export interface BatchChoice {
  id: string;
  name: string;
}

function batchChoicesQuery(everyBatch: boolean) {
  return queryOptions({
    queryKey: ['labs', 'batch-choices', everyBatch],
    queryFn: async (): Promise<BatchChoice[]> => {
      const answer = everyBatch
        ? await answerOf(studioApi.GET('/api/people/cohorts'))
        : await answerOf(studioApi.GET('/api/people/teaching/cohorts'));
      return answer.cohorts.map(({ id, name }) => ({ id, name }));
    },
  });
}

export function useBatchChoices() {
  const nav = useShellNav().data;
  const everyBatch = nav?.sections.some((section) => section.entries.some((entry) => entry.path === '/admin/batches')) ?? false;
  return useQuery({ ...batchChoicesQuery(everyBatch), enabled: nav !== undefined });
}

export const facultyChoicesQuery = queryOptions({
  queryKey: ['labs', 'faculty-choices'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/faculty'))).faculty,
});

export function joinTeam(lab: string, person: string, role: LabTeamRole, until: string | null) {
  return completed(
    studioApi.PUT('/api/labs/labs/{lab}/team/{person}', { params: { path: { lab, person } }, body: { role, until } }),
  );
}

export function leaveTeam(lab: string, person: string) {
  return completed(studioApi.DELETE('/api/labs/labs/{lab}/team/{person}', { params: { path: { lab, person } } }));
}

export function publish(lab: string, version: number, assignment: NewLabAssignment) {
  return answerOf(
    studioApi.POST('/api/labs/labs/{lab}/versions/{version}/assignments', {
      params: { path: { lab, version } },
      body: assignment,
    }),
  );
}

export const liveRefreshMs = 15 * 1000;

export function liveClassQuery(session: string) {
  return queryOptions({
    queryKey: ['labs', 'live', session],
    queryFn: () =>
      answerOf(studioApi.GET('/api/labs/class-slots/{slot}/live', { params: { path: { slot: session } } })),
    refetchInterval: liveRefreshMs,
  });
}

export function setAnswerLength(session: string, tokens: number) {
  return completed(
    studioApi.PUT('/api/labs/class-slots/{slot}/answer-length', {
      params: { path: { slot: session } },
      body: { answer_tokens: tokens },
    }),
  );
}

export function restoreAnswerLength(session: string) {
  return completed(
    studioApi.DELETE('/api/labs/class-slots/{slot}/answer-length', { params: { path: { slot: session } } }),
  );
}
