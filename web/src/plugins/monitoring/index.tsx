import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const MonitoringPage = lazy(() => import('./MonitoringPage'));

export const monitoringPlugin: StudioPlugin = {
  id: 'monitoring',
  routes: [{ path: 'admin/monitoring', element: <MonitoringPage /> }],
  nav: [{ path: '/admin/monitoring', icon: 'gpu' }],
};
