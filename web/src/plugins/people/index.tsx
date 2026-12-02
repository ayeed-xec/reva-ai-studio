import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const UsersPage = lazy(() => import('./UsersPage'));

export const peoplePlugin: StudioPlugin = {
  id: 'people',
  routes: [{ path: 'admin/users', element: <UsersPage /> }],
  nav: [{ path: '/admin/users', icon: 'users' }],
};
