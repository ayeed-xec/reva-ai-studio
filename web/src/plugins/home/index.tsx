import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const HomePage = lazy(() => import('./HomePage'));

export const homePlugin: StudioPlugin = {
  id: 'home',
  routes: [{ index: true, element: <HomePage /> }],
  nav: [{ path: '/', icon: 'home' }],
};
