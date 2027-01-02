import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query';
import { answerOf, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { fromStudioInput, studioDayAfter } from '../../ui/formatDate';

type Schemas = components['schemas'];
export type AdminSettings = Schemas['AdminSettings'];
export type PlatformSettings = Schemas['PlatformSettings'];
export type SettingRanges = Schemas['SettingRanges'];
export type AdminPerson = Schemas['AdminPerson'];
export type RouterTier = Schemas['RouterTier'];
export type TierModels = Schemas['TierModels'];
export type ModelSwitch = Schemas['ModelSwitch'];
export type ModelSwitchRequest = Schemas['ModelSwitchRequest'];
export type SwitchOutcome = Schemas['SwitchResolutionRequest']['outcome'];
export type AuditEntry = Schemas['AuditEntry'];
export type GatewayModelSwitch = Schemas['GatewayModelSwitch'];
export type Backups = Schemas['Backups'];
export type BackupRun = Schemas['BackupRun'];

export const SWITCH_MODELS = 'gateway.configure';

export interface AuditFilters {
  actor: string;
  action: string;
  from: string;
  to: string;
  area: string;
  anonymous: string;
}

export const noAuditFilters: AuditFilters = { actor: '', action: '', from: '', to: '', area: '', anonymous: '' };

export const auditAreas: readonly { value: string; label: string }[] = [
  { value: 'host', label: 'Sign-in and studio settings' },
  { value: 'access', label: 'Roles and permissions' },
  { value: 'admin', label: 'Administration' },
  { value: 'booking', label: 'GPU bookings' },
  { value: 'chat', label: 'Chat' },
  { value: 'clusterops', label: 'Cluster console' },
  { value: 'datasets', label: 'Datasets' },
  { value: 'finetune', label: 'Fine-tuning' },
  { value: 'gateway', label: 'Class model gateway' },
  { value: 'grading', label: 'Grading' },
  { value: 'insights', label: 'Insights' },
  { value: 'kaggle', label: 'Kaggle' },
  { value: 'labs', label: 'Labs' },
  { value: 'models', label: 'Models' },
  { value: 'monitoring', label: 'GPU monitoring' },
  { value: 'notebooks', label: 'Notebooks' },
  { value: 'notifications', label: 'Notifications' },
  { value: 'people', label: 'People and batches' },
  { value: 'planner', label: 'Calendar and planner' },
  { value: 'queue', label: 'Training queue' },
];

export function areaName(plugin: string | null) {
  return auditAreas.find((area) => area.value === (plugin ?? 'host'))?.label ?? plugin ?? 'Sign-in and studio settings';
}

export const routerTiers: readonly RouterTier[] = ['student', 'researcher'];

export const tierLabels: Record<RouterTier, string> = {
  student: 'Student',
  researcher: 'Researcher',
};

export const settingsQuery = queryOptions({
  queryKey: ['admin', 'settings'],
  queryFn: () => answerOf(studioApi.GET('/api/admin/settings')),
});

export function saveSettings(settings: PlatformSettings): Promise<AdminSettings> {
  return answerOf(studioApi.PUT('/api/admin/settings', { body: settings }));
}

export const catalogueQuery = queryOptions({
  queryKey: ['admin', 'models'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/admin/models'))).tiers,
});

export const modelsOffQuery = queryOptions({
  queryKey: ['admin', 'models-off'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/gateway/model-availability'))).off,
});

export function switchModel(model: string, on: boolean): Promise<GatewayModelSwitch> {
  return answerOf(
    studioApi.PUT('/api/gateway/model-availability/{model}', { params: { path: { model } }, body: { on } }),
  );
}

export const switchesQuery = queryOptions({
  queryKey: ['admin', 'model-switches'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/admin/model-switches'))).switches,
});

export function requestSwitch(request: ModelSwitchRequest): Promise<ModelSwitch> {
  return answerOf(studioApi.POST('/api/admin/model-switches', { body: request }));
}

export function resolveSwitch(id: string, outcome: SwitchOutcome, note: string): Promise<ModelSwitch> {
  return answerOf(
    studioApi.POST('/api/admin/model-switches/{id}/resolution', {
      params: { path: { id } },
      body: { outcome, note },
    }),
  );
}

export const actorsQuery = queryOptions({
  queryKey: ['admin', 'audit', 'actors'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/admin/audit/actors'))).actors,
  staleTime: 5 * 60 * 1000,
});

function studioMidnight(date: string, daysLater: number): string {
  return fromStudioInput(`${studioDayAfter(date, daysLater)}T00:00`);
}

interface AuditQuery {
  actor?: string;
  action?: string;
  from?: string;
  to?: string;
  area?: string;
  anonymous_refusals?: boolean;
}

function auditQuery(filters: AuditFilters): AuditQuery {
  const query: AuditQuery = {};
  const action = filters.action.trim();
  if (filters.actor !== '') {
    query.actor = filters.actor;
  }
  if (action !== '') {
    query.action = action;
  }
  if (filters.from !== '') {
    query.from = studioMidnight(filters.from, 0);
  }
  if (filters.to !== '') {
    query.to = studioMidnight(filters.to, 1);
  }
  if (filters.area !== '') {
    query.area = filters.area;
  }
  if (filters.anonymous === 'shown') {
    query.anonymous_refusals = true;
  }
  return query;
}

export function auditLogQuery(filters: AuditFilters) {
  return infiniteQueryOptions({
    queryKey: ['admin', 'audit', 'entries', filters],
    queryFn: ({ pageParam }) =>
      answerOf(
        studioApi.GET('/api/admin/audit', {
          params: { query: pageParam === '' ? auditQuery(filters) : { ...auditQuery(filters), cursor: pageParam } },
        }),
      ),
    initialPageParam: '',
    getNextPageParam: (page) => page.next_cursor ?? undefined,
  });
}

export async function exportAuditLog(filters: AuditFilters): Promise<string> {
  const { data, error, response } = await studioApi.GET('/api/admin/audit/export', {
    params: { query: auditQuery(filters) },
    parseAs: 'text',
  });
  if (!response.ok || data === undefined) {
    throw refusal(response, error);
  }
  return data;
}

export const backupsQuery = queryOptions({
  queryKey: ['admin', 'backups'],
  queryFn: () => answerOf(studioApi.GET('/api/admin/backups')),
});
