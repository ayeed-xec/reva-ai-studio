import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const ReleasesPage = lazy(() => import('./ReleasesPage'));

export const releasesPlugin: StudioPlugin = {
  id: 'releases',
  routes: [{ path: 'releases', element: <ReleasesPage /> }],
  nav: [{ path: '/releases', icon: 'releases' }],
};
