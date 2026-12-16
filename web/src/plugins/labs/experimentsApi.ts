import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type LabExperiment = Schemas['LabExperiment'];
export type LabExperimentFields = Schemas['LabExperimentFields'];
export type LabExperimentList = Schemas['LabExperimentList'];
export type LabExperimentDraft = Schemas['LabExperimentDraft'];
export type LabChangeNotice = Schemas['LabChangeNotice'];
export type LabDevice = Schemas['LabDevice'];
export type LabAiHelp = Schemas['LabAiHelp'];

export const timetablePath = '/timetable';

export const aiHelpLabels: Record<LabAiHelp, string> = {
  full: 'Full help',
  hints: 'Hints and explanations only',
  off: 'Off',
};

export const deviceLabels: Record<LabDevice, string> = {
  cpu: 'CPU',
  gpu: 'GPU',
};

export function experimentsKey(lab: string, version: number) {
  return ['labs', 'lab', lab, 'experiments', version] as const;
}

export function experimentsQuery(lab: string, version: number) {
  return queryOptions({
    queryKey: experimentsKey(lab, version),
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/labs/labs/{lab}/versions/{version}/experiments', {
          params: { path: { lab, version } },
        }),
      ),
  });
}

export function addExperiment(lab: string, version: number, fields: LabExperimentFields) {
  return answerOf(
    studioApi.POST('/api/labs/labs/{lab}/versions/{version}/experiments', {
      params: { path: { lab, version } },
      body: fields,
    }),
  );
}

export function editExperiment(lab: string, version: number, experiment: string, fields: LabExperimentFields) {
  return answerOf(
    studioApi.PUT('/api/labs/labs/{lab}/versions/{version}/experiments/{experiment}', {
      params: { path: { lab, version, experiment } },
      body: fields,
    }),
  );
}

export function removeExperiment(lab: string, version: number, experiment: string) {
  return completed(
    studioApi.DELETE('/api/labs/labs/{lab}/versions/{version}/experiments/{experiment}', {
      params: { path: { lab, version, experiment } },
    }),
  );
}

export async function uploadPrivate(
  lab: string,
  version: number,
  experiment: string,
  kind: 'solution' | 'checks',
  file: Blob,
): Promise<void> {
  const path = `/api/labs/labs/${lab}/versions/${String(version)}/experiments/${experiment}/${kind}`;
  const response = await fetch(new URL(path, window.location.origin), {
    method: 'PUT',
    headers: { 'content-type': 'application/octet-stream' },
    body: file,
  });
  if (!response.ok) {
    const body: unknown = await response.json().catch(() => undefined);
    throw refusal(response, body);
  }
}

export function draftExperiment(lab: string, version: number, experiment: string) {
  return answerOf(
    studioApi.POST('/api/labs/labs/{lab}/versions/{version}/experiments/{experiment}/draft', {
      params: { path: { lab, version, experiment } },
    }),
  );
}

export function reviewDraft(lab: string, version: number, experiment: string) {
  return answerOf(
    studioApi.GET('/api/labs/labs/{lab}/versions/{version}/experiments/{experiment}/draft', {
      params: { path: { lab, version, experiment } },
    }),
  );
}

export function decideDraft(lab: string, version: number, experiment: string, accept: boolean) {
  return completed(
    studioApi.PUT('/api/labs/labs/{lab}/versions/{version}/experiments/{experiment}/draft', {
      params: { path: { lab, version, experiment } },
      body: { accept },
    }),
  );
}

export function copyLab(lab: string, version: number, slug: string, title: string) {
  return answerOf(
    studioApi.POST('/api/labs/labs/{lab}/versions/{version}/copies', {
      params: { path: { lab, version } },
      body: { slug, title },
    }),
  );
}

export function correctLab(lab: string, version: number, note: string, acknowledgedUntested: boolean) {
  return answerOf(
    studioApi.POST('/api/labs/labs/{lab}/versions/{version}/corrections', {
      params: { path: { lab, version } },
      body: { note, acknowledged_untested: acknowledgedUntested },
    }),
  );
}

export function describeChange(change: LabChangeNotice['changes'][number]) {
  if (change.change === 'added') {
    return `${change.title}: added`;
  }
  if (change.change === 'removed') {
    return `${change.title}: removed`;
  }
  return `${change.title}: changed ${change.fields.join(', ')}`;
}
