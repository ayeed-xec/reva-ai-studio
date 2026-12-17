import { lazy } from 'react';
import { Navigate } from 'react-router';
import type { StudioPlugin } from '../../shell/plugin';

const AccessKeysPage = lazy(() => import('./AccessKeysPage'));
const EveryKeyPage = lazy(() => import('./EveryKeyPage'));
const KeyRulesPage = lazy(() => import('./KeyRulesPage'));
const GatewayPage = lazy(() => import('./GatewayPage'));
const MyUsagePage = lazy(() => import('./MyUsagePage'));
const BudgetsPage = lazy(() => import('./BudgetsPage'));
const AdminUsagePage = lazy(() => import('./UsageReportPage').then((page) => ({ default: page.AdminUsagePage })));
const BatchUsagePage = lazy(() => import('./UsageReportPage').then((page) => ({ default: page.BatchUsagePage })));
const AdminPersonUsagePage = lazy(() =>
  import('./PersonUsagePage').then((page) => ({ default: page.AdminPersonUsagePage })),
);
const BatchPersonUsagePage = lazy(() =>
  import('./PersonUsagePage').then((page) => ({ default: page.BatchPersonUsagePage })),
);

export const gatewayPlugin: StudioPlugin = {
  id: 'gateway',
  routes: [
    { path: 'playground', element: <Navigate to="/chat" replace /> },
    { path: 'access-keys', element: <AccessKeysPage /> },
    { path: 'usage', element: <MyUsagePage /> },
    { path: 'teaching/usage', element: <BatchUsagePage /> },
    { path: 'teaching/usage/people/:userId', element: <BatchPersonUsagePage /> },
    { path: 'admin/gateway', element: <GatewayPage /> },
    { path: 'admin/usage', element: <AdminUsagePage /> },
    { path: 'admin/usage/people/:userId', element: <AdminPersonUsagePage /> },
    { path: 'admin/budgets', element: <BudgetsPage /> },
    { path: 'admin/access-keys', element: <EveryKeyPage /> },
    { path: 'admin/settings/access-keys', element: <KeyRulesPage /> },
  ],
  nav: [
    { path: '/access-keys', icon: 'key' },
    { path: '/usage', icon: 'usage' },
    { path: '/teaching/usage', icon: 'pie' },
    { path: '/admin/gateway', icon: 'gauge' },
    { path: '/admin/usage', icon: 'tokens' },
    { path: '/admin/budgets', icon: 'budget' },
    { path: '/admin/access-keys', icon: 'keyList' },
    { path: '/admin/settings/access-keys', icon: 'keyRules' },
  ],
};
