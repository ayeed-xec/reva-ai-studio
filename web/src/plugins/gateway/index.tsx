import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const PlaygroundPage = lazy(() => import('./PlaygroundPage'));
const AccessKeysPage = lazy(() => import('./AccessKeysPage'));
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
    { path: 'playground', element: <PlaygroundPage /> },
    { path: 'access-keys', element: <AccessKeysPage /> },
    { path: 'usage', element: <MyUsagePage /> },
    { path: 'teaching/usage', element: <BatchUsagePage /> },
    { path: 'teaching/usage/people/:userId', element: <BatchPersonUsagePage /> },
    { path: 'admin/gateway', element: <GatewayPage /> },
    { path: 'admin/usage', element: <AdminUsagePage /> },
    { path: 'admin/usage/people/:userId', element: <AdminPersonUsagePage /> },
    { path: 'admin/budgets', element: <BudgetsPage /> },
  ],
  nav: [
    { path: '/playground', icon: 'chat' },
    { path: '/access-keys', icon: 'key' },
    { path: '/usage', icon: 'usage' },
    { path: '/teaching/usage', icon: 'usage' },
    { path: '/admin/gateway', icon: 'model' },
    { path: '/admin/usage', icon: 'usage' },
    { path: '/admin/budgets', icon: 'budget' },
  ],
};
