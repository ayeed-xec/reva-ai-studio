import { http, HttpResponse } from 'msw';
import type { ShellNav } from '../../api/client';
import { r0AdminNav, r0StudentNav } from '../../mocks/navigation';
import type { AddonPage, Approval, Installation, InstallationCall } from './api';

export const addonsAdminNav: ShellNav = {
  ...r0AdminNav,
  sections: [
    ...r0AdminNav.sections.map((section) =>
      section.title === 'Administration'
        ? { ...section, entries: [...section.entries, { plugin: 'extensions', path: '/admin/addons', label: 'Manage add-ons' }] }
        : section,
    ),
    { title: 'Add-ons', entries: [{ plugin: 'extensions', path: '/addons', label: 'Add-ons' }] },
  ],
};

export const addonsStudentNav: ShellNav = {
  ...r0StudentNav,
  sections: [...r0StudentNav.sections, { title: 'Add-ons', entries: [{ plugin: 'extensions', path: '/addons', label: 'Add-ons' }] }],
};

export const waitingHello: Installation = {
  id: '0193f7a2-0000-7000-8000-000000000001',
  extension_id: 'hellopy',
  name: 'Hello from Python',
  version: '1.0.0',
  base_url: 'http://127.0.0.1:8801',
  state: 'waiting_for_approval',
  health: 'unknown',
  requested_permissions: [
    { name: 'shell.navigate', description: 'Show its pages to everyone who is signed in' },
    { name: 'people.list_users', description: "See people's names and email addresses" },
  ],
  approved_permissions: [],
  events: ['labs.published'],
  schedules: [],
  pages: [{ label: 'Hello', path: '/hello' }],
  installed_at: '2026-12-02T09:00:00Z',
  approved_at: null,
};

export const helloOn: Installation = {
  ...waitingHello,
  state: 'on',
  health: 'responding',
  approved_permissions: ['shell.navigate', 'people.list_users'],
  approved_at: '2026-12-02T09:05:00Z',
};

export const approval: Approval = {
  installation: helloOn,
  credentials: {
    host_url: 'https://studio.example.edu',
    installation_token: 'fixture-access-key',
    webhook_secret: 'fixture-signing-secret',
  },
};

export const recentCalls: InstallationCall[] = [
  {
    at: '2026-12-02T09:10:00Z',
    method: 'GET',
    path: '/api/ext/hellopy/greeting',
    status: 200,
    actor_id: '0190c4a2-1111-7000-8000-000000000001',
  },
  { at: '2026-12-02T09:09:00Z', method: 'PUT', path: '/api/extensions/v1/kv/labs_published', status: 200, actor_id: null },
];

export const helloPage: AddonPage = {
  extension_id: 'hellopy',
  extension_name: 'Hello from Python',
  label: 'Hello',
  section: 'Extensions',
  path: '/hello',
};

export const extensionsHandlers = [
  http.get('*/api/extensions/installations', () => HttpResponse.json({ installations: [helloOn] })),
  http.get(`*/api/extensions/installations/${helloOn.id}/calls`, () => HttpResponse.json({ calls: recentCalls })),
  http.get('*/api/extensions/pages', () => HttpResponse.json({ pages: [helloPage] })),
];
