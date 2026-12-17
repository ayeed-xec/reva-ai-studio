import { http, HttpResponse } from 'msw';
import type { ShellNav } from '../../api/client';
import { r0AdminNav } from '../../mocks/navigation';
import type { AdminPerson, AdminSettings, AuditEntry, BackupRun, Backups, ModelSwitch, TierModels } from './api';

export const lakshmi: AdminPerson = { id: '0190c4a2-1111-7000-8000-000000000001', display_name: 'Lakshmi Anand' };
export const priya: AdminPerson = { id: '0190c4a2-2222-7000-8000-000000000002', display_name: 'Priya Nair' };

const consoleEntries = [
  { plugin: 'admin', path: '/admin/settings', label: 'Settings' },
  { plugin: 'admin', path: '/admin/models', label: 'Model catalogue' },
  { plugin: 'admin', path: '/admin/audit', label: 'Audit log' },
  { plugin: 'admin', path: '/admin/backups', label: 'Backups' },
];

export const adminConsoleNav: ShellNav = {
  ...r0AdminNav,
  sections: r0AdminNav.sections.map((section) =>
    section.title === 'Administration' ? { ...section, entries: [...section.entries, ...consoleEntries] } : section,
  ),
};

export const savedSettings: AdminSettings = {
  settings: {
    student_in_flight_requests: 1,
    student_max_input_tokens: 512,
    student_max_output_tokens: 512,
    class_group_size: 20,
    notebook_cpu_cores: 2,
    notebook_memory_gib: 4,
    students_train_on_gpu: false,
    admin_contact: '',
  },
  ranges: {
    student_in_flight_requests: { min: 1, max: 8 },
    student_max_input_tokens: { min: 128, max: 65535 },
    student_max_output_tokens: { min: 16, max: 65535 },
    class_group_size: { min: 1, max: 100 },
    notebook_cpu_cores: { min: 1, max: 8 },
    notebook_memory_gib: { min: 1, max: 32 },
  },
  changed: { by: lakshmi, at: '2026-12-01T09:05:00Z' },
};

export const catalogue: TierModels[] = [
  {
    tier: 'student',
    models: [
      { id: 'student-chat-8b', kind: 'chat' },
      { id: 'student-embed', kind: 'embedding' },
    ],
    problem: null,
  },
  {
    tier: 'researcher',
    models: [],
    problem:
      'The researcher router did not list its models: the inference service could not be reached (connection refused); try the request again shortly',
  },
];

export const waitingSwitch: ModelSwitch = {
  id: '0190c4a2-3333-7000-8000-000000000003',
  tier: 'researcher',
  current: null,
  requested: 'researcher-chat-70b',
  reason: 'The NLP research group needs a larger model',
  state: 'requested',
  requested_by: lakshmi,
  requested_at: '2026-12-01T10:00:00Z',
  resolution: null,
};

export const completedSwitch: ModelSwitch = {
  id: '0190c4a2-4444-7000-8000-000000000004',
  tier: 'student',
  current: 'student-chat-3b',
  requested: 'student-chat-8b',
  reason: 'Year 3 NLP needs a longer context window',
  state: 'completed',
  requested_by: lakshmi,
  requested_at: '2026-11-20T09:00:00Z',
  resolution: { by: lakshmi, at: '2026-11-21T15:30:00Z', note: 'Switched by the cluster administrator' },
};

export const auditEntries: AuditEntry[] = [
  {
    id: '0190c4a2-5555-7000-8000-000000000005',
    at: '2026-12-01T09:06:00Z',
    actor: priya,
    summary: 'Changed the studio settings',
    method: 'PUT',
    path: '/api/admin/settings',
    plugin: 'admin',
    status: 403,
    request_id: 'request-2',
    target: null,
    detail: null,
  },
  {
    id: '0190c4a2-6666-7000-8000-000000000006',
    at: '2026-12-01T09:05:00Z',
    actor: lakshmi,
    summary: 'Changed the studio settings',
    method: 'PUT',
    path: '/api/admin/settings',
    plugin: 'admin',
    status: 200,
    request_id: 'request-1',
    target: null,
    detail: null,
  },
  {
    id: '0190c4a2-7777-7000-8000-000000000007',
    at: '2026-12-01T09:00:00Z',
    actor: null,
    summary: 'Signed in with a password',
    method: 'POST',
    path: '/api/auth/local/sign-in',
    plugin: null,
    status: 204,
    request_id: 'request-0',
    target: null,
    detail: null,
  },
];

export const lastNightsBackup: BackupRun = {
  id: '0190c4a2-9999-7000-8000-000000000001',
  started_at: '2026-12-16T21:00:02Z',
  finished_at: '2026-12-16T21:04:10Z',
  outcome: 'succeeded',
  archive_name: 'studio-backup-20261216T210002Z.tar',
  size_bytes: 52_428_800,
  table_count: 146,
  file_count: 1204,
  error: null,
  archive_removed: false,
  copy: null,
  copy_error: null,
};

export const failedBackup: BackupRun = {
  id: '0190c4a2-9999-7000-8000-000000000002',
  started_at: '2026-12-17T21:00:01Z',
  finished_at: '2026-12-17T21:00:03Z',
  outcome: 'failed',
  archive_name: null,
  size_bytes: null,
  table_count: null,
  file_count: null,
  error: 'pg_dump failed: connection to server at "postgres" failed: Connection refused',
  archive_removed: false,
  copy: null,
  copy_error: null,
};

export const freshBackups: Backups = {
  state: 'fresh',
  warning: null,
  last_success: lastNightsBackup,
  runs: [lastNightsBackup],
};

export const staleBackups: Backups = {
  ...freshBackups,
  state: 'stale',
  warning:
    "The newest successful backup is more than 26 hours old, so last night's backup did not run or did not finish",
};

export const failedBackups: Backups = {
  state: 'failed',
  warning: "The last backup failed, so the studio's newest data is not backed up",
  last_success: lastNightsBackup,
  runs: [failedBackup, lastNightsBackup],
};

export const adminHandlers = [
  http.get('*/api/admin/backups', () => HttpResponse.json(freshBackups)),
  http.get('*/api/admin/settings', () => HttpResponse.json(savedSettings)),
  http.get('*/api/admin/models', () => HttpResponse.json({ tiers: catalogue })),
  http.get('*/api/admin/model-switches', () => HttpResponse.json({ switches: [waitingSwitch, completedSwitch] })),
  http.get('*/api/admin/audit', () => HttpResponse.json({ entries: auditEntries, next_cursor: null })),
  http.get('*/api/admin/audit/actors', () => HttpResponse.json({ actors: [lakshmi, priya] })),
];
