import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import type { PillTone } from '../../ui/Pill';

type Schemas = components['schemas'];
export type ClusterAction = Schemas['ClusterAction'];
export type ClusterPlan = Schemas['ClusterPlan'];
export type ClusterActionRecord = Schemas['ClusterActionRecord'];
export type ClusterArea = Schemas['ClusterArea'];
export type ClusterServer = Schemas['ClusterServer'];
export type ClusterProgramOnServer = Schemas['ClusterProgramOnServer'];
export type ClusterSpace = Schemas['ClusterSpace'];
export type ClusterAlert = Schemas['ClusterAlert'];
export type ClusterCheck = Schemas['ClusterCheck'];
export type ClusterProgram = Schemas['ClusterProgram'];
export type ClusterService = Schemas['ClusterService'];
export type ClusterContainer = Schemas['ClusterContainer'];
export type ClusterEvent = Schemas['ClusterEvent'];
export type ClusterRunbook = Schemas['ClusterRunbook'];
export type ClusterRun = Schemas['ClusterRun'];
export type ClusterRunRequest = Schemas['ClusterRunRequest'];
export type ProgramHealth = Schemas['ProgramHealth'];
export type ClusterOutcome = Schemas['ClusterOutcome'];
export type ClusterServerFiles = Schemas['ClusterServerFiles'];
export type ClusterFolder = Schemas['ClusterFolder'];
export type ClusterTier = Schemas['ClusterTier'];
export type ClusterEngine = Schemas['ClusterEngine'];
export type ClusterEngineModel = Schemas['ClusterEngineModel'];
export type ClusterServingChange = Schemas['ClusterServingChange'];
export type ClusterServingMove = Schemas['ClusterServingStepRequest']['step'];
export type ClusterVolume = Schemas['ClusterVolume'];

const refreshEvery = 30 * 1000;

export const consoleKey = ['clusterops'] as const;

export const areasQuery = queryOptions({
  queryKey: [...consoleKey, 'areas'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/areas')),
});

export const serversQuery = queryOptions({
  queryKey: [...consoleKey, 'servers'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/nodes'))).servers,
  refetchInterval: refreshEvery,
});

export const serverQuery = (name: string) =>
  queryOptions({
    queryKey: [...consoleKey, 'servers', name],
    queryFn: () => answerOf(studioApi.GET('/api/clusterops/nodes/{name}', { params: { path: { name } } })),
    refetchInterval: refreshEvery,
  });

export const spacesQuery = queryOptions({
  queryKey: [...consoleKey, 'spaces'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/namespaces'))).spaces,
  refetchInterval: refreshEvery,
});

export const alertsQuery = queryOptions({
  queryKey: [...consoleKey, 'alerts'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/monitoring/alerts'))).alerts,
  refetchInterval: refreshEvery,
});

export const checksQuery = queryOptions({
  queryKey: [...consoleKey, 'checks'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/monitoring/checks'))).checks,
});

export const linksQuery = queryOptions({
  queryKey: [...consoleKey, 'links'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/monitoring/links')),
  staleTime: Infinity,
});

export const programsQuery = queryOptions({
  queryKey: [...consoleKey, 'programs'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/troubleshoot/programs')),
  refetchInterval: refreshEvery,
});

export const programQuery = (namespace: string, name: string) =>
  queryOptions({
    queryKey: [...consoleKey, 'programs', namespace, name],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/clusterops/troubleshoot/programs/{namespace}/{name}', {
          params: { path: { namespace, name } },
        }),
      ),
  });

export const logQuery = (namespace: string, name: string) =>
  queryOptions({
    queryKey: [...consoleKey, 'programs', namespace, name, 'log'],
    queryFn: async () =>
      (
        await answerOf(
          studioApi.GET('/api/clusterops/troubleshoot/programs/{namespace}/{name}/log', {
            params: { path: { namespace, name } },
          }),
        )
      ).log,
  });

export const historyQuery = queryOptions({
  queryKey: [...consoleKey, 'history'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/actions/history'))).actions,
});

export const runbooksQuery = queryOptions({
  queryKey: [...consoleKey, 'runbooks'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/runbooks')),
});

export const modelFilesQuery = queryOptions({
  queryKey: [...consoleKey, 'models'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/models')),
  refetchInterval: refreshEvery,
});

export const servingQuery = queryOptions({
  queryKey: [...consoleKey, 'serving'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/serving')),
  refetchInterval: refreshEvery,
});

export const volumesQuery = queryOptions({
  queryKey: [...consoleKey, 'backup'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/backup'))).volumes,
  refetchInterval: refreshEvery,
});

export const modelListKeys = [
  ['chat', 'models'],
  ['admin', 'models'],
  ['gateway', 'models'],
  ['gateway', 'playground-models'],
] as const;

export function stepChange(id: string, step: ClusterServingMove): Promise<ClusterServingChange> {
  return answerOf(studioApi.POST('/api/clusterops/serving/changes/{id}', { params: { path: { id } }, body: { step } }));
}

export const previewQuery = (action: ClusterAction) =>
  queryOptions({
    queryKey: [...consoleKey, 'preview', action],
    queryFn: () => answerOf(studioApi.POST('/api/clusterops/actions/preview', { body: { action } })),
    staleTime: 0,
    gcTime: 0,
    retry: false,
  });

export function applyChange(
  plan: ClusterPlan,
  reason: string,
  typedName: string,
): Promise<ClusterActionRecord> {
  return answerOf(
    studioApi.POST('/api/clusterops/actions/apply', {
      body: {
        action: plan.action,
        fingerprint: plan.fingerprint,
        reason,
        typed_name: plan.confirm_by_typing === null ? null : typedName,
      },
    }),
  );
}

export function startRun(request: ClusterRunRequest): Promise<ClusterRun> {
  return answerOf(studioApi.POST('/api/clusterops/runbooks/runs', { body: request }));
}

export function finishStep(id: string): Promise<ClusterRun> {
  return answerOf(studioApi.POST('/api/clusterops/runbooks/runs/{id}/next-step', { params: { path: { id } } }));
}

export const healthWords: Record<ProgramHealth, { label: string; tone: PillTone }> = {
  running: { label: 'Running', tone: 'ok' },
  starting: { label: 'Starting', tone: 'info' },
  waiting: { label: 'Waiting to start', tone: 'warn' },
  crashing: { label: 'Crashing', tone: 'err' },
  cannot_start: { label: 'Cannot start', tone: 'err' },
  finished: { label: 'Finished', tone: 'neutral' },
  failed: { label: 'Stopped with an error', tone: 'err' },
};

export const outcomeWords: Record<ClusterOutcome, { label: string; tone: PillTone }> = {
  done: { label: 'Done', tone: 'ok' },
  partly_done: { label: 'Partly done', tone: 'warn' },
  failed: { label: 'Failed', tone: 'err' },
  dry_run: { label: 'Checked only', tone: 'info' },
};

export const changeWords: Record<string, string> = {
  cordon: 'Pause new work on',
  uncordon: 'Allow new work on',
  drain: 'Move all work off',
  set_group: 'Change the group of',
  restart_service: 'Restart',
  scan_model_folders: 'Check folder sizes on',
  download_model: 'Download a model to',
  remove_model_folder: 'Delete the folder',
  scale_engine: 'Start or stop',
  tune_engine: 'Change the memory settings of',
  set_tool_calling: 'Change tool calling of',
  switch_model: 'Switch the model of',
  add_engine: 'Add the engine',
  remove_engine: 'Remove the engine',
  snapshot_volume: 'Take a snapshot of',
};

export const areaPages: Partial<Record<ClusterArea['id'], string>> = {
  nodes: '/clusterops/servers',
  models: '/clusterops/models',
  serving: '/clusterops/serving',
  backup: '/clusterops/backups',
  namespaces: '/clusterops/spaces',
  monitoring: '/clusterops/alerts',
  troubleshoot: '/clusterops/problems',
};
