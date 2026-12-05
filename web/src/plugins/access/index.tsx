import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const AccessPage = lazy(() => import('./AccessPage'));

export const accessPlugin: StudioPlugin = {
  id: 'access',
  routes: [{ path: 'admin/access', element: <AccessPage /> }],
  nav: [{ path: '/admin/access', icon: 'shield' }],
};
