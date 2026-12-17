import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const SettingsPage = lazy(() => import('./SettingsPage'));
const ModelCataloguePage = lazy(() => import('./ModelCataloguePage'));
const AuditLogPage = lazy(() => import('./AuditLogPage'));
const BackupsPage = lazy(() => import('./BackupsPage'));

export const adminPlugin: StudioPlugin = {
  id: 'admin',
  routes: [
    { path: 'admin/settings', element: <SettingsPage /> },
    { path: 'admin/models', element: <ModelCataloguePage /> },
    { path: 'admin/audit', element: <AuditLogPage /> },
    { path: 'admin/backups', element: <BackupsPage /> },
  ],
  nav: [
    { path: '/admin/settings', icon: 'settings' },
    { path: '/admin/models', icon: 'toggle' },
    { path: '/admin/audit', icon: 'audit' },
    { path: '/admin/backups', icon: 'backup' },
  ],
};
