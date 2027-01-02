import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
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
export type ClusterPrograms = Schemas['ClusterPrograms'];
export type ClusterService = Schemas['ClusterService'];
export type ClusterContainer = Schemas['ClusterContainer'];
export type ClusterEvent = Schemas['ClusterEvent'];
export type ClusterRunbook = Schemas['ClusterRunbook'];
export type ClusterRun = Schemas['ClusterRun'];
export type ClusterRunRequest = Schemas['ClusterRunRequest'];
export type ProgramHealth = Schemas['ProgramHealth'];
export type ClusterOutcome = Schemas['ClusterOutcome'];
export type ClusterProjectRole = Schemas['ClusterProjectRole'];
export type ClusterSession = Schemas['ClusterSession'];
export type ClusterSessionList = Schemas['ClusterSessionList'];
export type ClusterSetting = Schemas['ClusterSetting'];
export type ClusterSessionSettings = Schemas['ClusterSessionSettings'];
export type ClusterCapacity = Schemas['ClusterCapacity'];
export type OffloadSlotHolder = Schemas['OffloadSlotHolder'];
export type OffloadDrive = Schemas['OffloadDrive'];
export type ClusterStorageVolume = Schemas['ClusterStorageVolume'];
export type ClusterStorageList = Schemas['ClusterStorageList'];
export type ClusterServerFiles = Schemas['ClusterServerFiles'];
export type ClusterFolder = Schemas['ClusterFolder'];
export type ClusterTier = Schemas['ClusterTier'];
export type ClusterEngine = Schemas['ClusterEngine'];
export type ClusterEngineModel = Schemas['ClusterEngineModel'];
export type ClusterServingChange = Schemas['ClusterServingChange'];
export type ClusterServingMove = Schemas['ClusterServingStepRequest']['step'];
export type ClusterModelFiles = Schemas['ClusterModelFiles'];
export type ClusterModelCheck = Schemas['ClusterModelCheck'];
export type ClusterTransfer = Schemas['ClusterTransfer'];
export type ClusterUpload = Schemas['ClusterUpload'];
export type ClusterUploadList = Schemas['ClusterUploadList'];
export type ClusterAnswers = Schemas['ClusterAnswers'];
export type ClusterReadiness = Schemas['ClusterReadiness'];
export type ClusterFinding = Schemas['ClusterFinding'];

const refreshEvery = 15 * 1000;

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

export const sessionsQuery = queryOptions({
  queryKey: [...consoleKey, 'sessions'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/sessions')),
  refetchInterval: refreshEvery,
});

export const capacityQuery = queryOptions({
  queryKey: [...consoleKey, 'session-capacity'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/sessions/capacity')),
  refetchInterval: refreshEvery,
});

export const sessionSettingsQuery = queryOptions({
  queryKey: [...consoleKey, 'session-settings'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/sessions/settings')),
});

export const storageQuery = queryOptions({
  queryKey: [...consoleKey, 'storage'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/storage/volumes')),
  refetchInterval: refreshEvery,
});

const liveEvery = 5 * 1000;

export const modelFilesQuery = queryOptions({
  queryKey: [...consoleKey, 'models'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/models')),
  refetchInterval: (query) =>
    query.state.data?.transfers.some((transfer) => transfer.state === 'starting' || transfer.state === 'running') ===
    true
      ? liveEvery
      : refreshEvery,
});

function copying(list: ClusterUploadList | undefined) {
  return (
    list?.uploads.some((upload) =>
      upload.copies.some((copy) => copy.state === 'waiting' || copy.state === 'sending'),
    ) === true
  );
}

export const uploadsQuery = queryOptions({
  queryKey: [...consoleKey, 'models', 'uploads'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/models/uploads')),
  refetchInterval: (query) => (copying(query.state.data) ? liveEvery : refreshEvery),
});

export function discardUpload(id: string) {
  return completed(
    studioApi.DELETE('/api/clusterops/models/uploads/{id}', {
      params: { path: { id } },
    }),
  );
}

export const answersQuery = (tier: string) =>
  queryOptions({
    queryKey: [...consoleKey, 'serving', 'answers', tier],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/clusterops/serving/answers/{tier}', {
          params: { path: { tier } },
        }),
      ),
    retry: false,
  });

export const readinessQuery = queryOptions({
  queryKey: [...consoleKey, 'readiness'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/readiness')),
  staleTime: 60 * 1000,
});

export const verdictWords: Record<ClusterFinding['verdict'], { label: string; tone: PillTone }> = {
  ready: { label: 'Ready', tone: 'ok' },
  warning: { label: 'Check', tone: 'warn' },
  blocked: { label: 'Blocks', tone: 'err' },
  unknown: { label: 'Not known yet', tone: 'neutral' },
};

export function modelPath(folder: string) {
  return `/data/models/${folder}`;
}

export function gigabytes(bytes: number) {
  const value = bytes / 1_000_000_000;
  return value >= 10
    ? `${value.toFixed(0)} GB`
    : value >= 0.1
      ? `${value.toFixed(1)} GB`
      : `${String(Math.ceil(bytes / 1_000_000))} MB`;
}

export const servingQuery = queryOptions({
  queryKey: [...consoleKey, 'serving'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/serving')),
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

export const historyQuery = queryOptions({
  queryKey: [...consoleKey, 'history'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/clusterops/actions/history'))).actions,
});

export const runbooksQuery = queryOptions({
  queryKey: [...consoleKey, 'runbooks'],
  queryFn: () => answerOf(studioApi.GET('/api/clusterops/runbooks')),
});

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

const healthy: readonly ProgramHealth[] = ['running', 'starting', 'finished'];

export function troubled(program: { health: ProgramHealth }) {
  return !healthy.includes(program.health);
}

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
  add_user: 'Add a person:',
  assign_role: 'Give a role to',
  remove_role: 'Remove a role from',
  deactivate_user: 'Deactivate',
  activate_user: 'Turn back on',
  stop_session: 'Stop the session of',
  restart_session: 'Restart the session of',
  edit_session_settings: 'Change the session settings',
  edit_session_template: 'Change the session template',
  expand_volume: 'Make bigger',
  snapshot_volume: 'Take a snapshot of',
  delete_volume: 'Delete',
  scan_model_folders: 'Check folder sizes on',
  download_model: 'Download a model to',
  remove_model_folder: 'Delete the folder',
  scale_engine: 'Start or stop',
  tune_engine: 'Change the memory settings of',
  set_tool_calling: 'Change tool calling of',
  switch_model: 'Switch the model of',
  add_engine: 'Add the engine',
  remove_engine: 'Remove the engine',
  change_engine_settings: 'Change the settings of',
  copy_uploaded_model: 'Copy an uploaded model to the tier',
  add_model_volume: 'Add the model volume',
};

export const areaPages: Partial<Record<ClusterArea['id'], string>> = {
  nodes: '/clusterops/servers',
  namespaces: '/clusterops/spaces',
  monitoring: '/clusterops/alerts',
  troubleshoot: '/clusterops/problems',
  access: '/admin/users',
  sessions: '/clusterops/sessions',
  storage: '/clusterops/storage',
  models: '/clusterops/models',
  serving: '/clusterops/serving',
  backup: '/clusterops/storage',
};

export const reclaimWords: Record<ClusterStorageVolume['reclaim'], string> = {
  delete: 'Files are erased when the volume is deleted',
  retain: 'Files stay on the disk if the volume is deleted',
  unknown: 'Not known',
};
