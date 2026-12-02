import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const UsersPage = lazy(() => import('./UsersPage'));
const BatchesPage = lazy(() => import('./BatchesPage'));
const BatchPage = lazy(() => import('./BatchPage'));
const MyBatchesPage = lazy(() => import('./MyBatchesPage'));
const MyBatchPage = lazy(() => import('./MyBatchPage'));

export const peoplePlugin: StudioPlugin = {
  id: 'people',
  routes: [
    { path: 'admin/users', element: <UsersPage /> },
    { path: 'admin/batches', element: <BatchesPage /> },
    { path: 'admin/batches/:cohortId', element: <BatchPage /> },
    { path: 'batches', element: <MyBatchesPage /> },
    { path: 'batches/:cohortId', element: <MyBatchPage /> },
  ],
  nav: [
    { path: '/admin/users', icon: 'users' },
    { path: '/admin/batches', icon: 'users' },
    { path: '/batches', icon: 'users' },
  ],
};
