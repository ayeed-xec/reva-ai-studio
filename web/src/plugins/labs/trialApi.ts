import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type LabTrial = Schemas['LabTrial'];
export type LabTrialEntry = Schemas['LabTrialEntry'];
export type LabTrialState = Schemas['LabTrialState'];

export const trialRefreshMs = 3000;

export type TrialSource = { kind: 'library'; id: string; version: number } | { kind: 'lab'; lab: string; version: number };

export function startTrial(source: TrialSource) {
  if (source.kind === 'library') {
    return answerOf(
      studioApi.POST('/api/labs/library/labs/{id}/versions/{version}/trials', {
        params: { path: { id: source.id, version: source.version } },
      }),
    );
  }
  return answerOf(
    studioApi.POST('/api/labs/labs/{lab}/versions/{version}/trials', {
      params: { path: { lab: source.lab, version: source.version } },
    }),
  );
}

function fetchTrial(source: TrialSource, trial: string) {
  if (source.kind === 'library') {
    return answerOf(
      studioApi.GET('/api/labs/library/labs/{id}/trials/{trial}', { params: { path: { id: source.id, trial } } }),
    );
  }
  return answerOf(
    studioApi.GET('/api/labs/labs/{lab}/versions/{version}/trials/{trial}', {
      params: { path: { lab: source.lab, version: source.version, trial } },
    }),
  );
}

export function trialQuery(source: TrialSource, trial: string) {
  return queryOptions({
    queryKey: ['labs', 'trial', trial],
    queryFn: () => fetchTrial(source, trial),
    refetchInterval: (query) => (query.state.data?.state === 'running' ? trialRefreshMs : false),
  });
}

export const trialStateLabels: Record<LabTrialState, string> = {
  running: 'Checking',
  checked: 'Checked',
  timed_out: 'Ran out of time',
  stopped: 'Stopped',
};
