import { lazy } from 'react';
import { Navigate } from 'react-router';
import type { StudioPlugin } from '../../shell/plugin';
import { findPeople } from './find';

const UsersPage = lazy(() => import('./UsersPage'));
const BatchesPage = lazy(() => import('./BatchesPage'));
const BatchPage = lazy(() => import('./BatchPage'));
const MyBatchesPage = lazy(() => import('./MyBatchesPage'));
const MyBatchPage = lazy(() => import('./MyBatchPage'));
const RequestsPage = lazy(() => import('./RequestsPage'));
const AccountPage = lazy(() => import('./AccountPage'));

export const peoplePlugin: StudioPlugin = {
  id: 'people',
  find: findPeople,
  routes: [
    { path: 'admin/users', element: <UsersPage /> },
    { path: 'admin/batches', element: <BatchesPage /> },
    { path: 'admin/batches/:cohortId', element: <BatchPage /> },
    { path: 'batches', element: <MyBatchesPage /> },
    { path: 'batches/:cohortId', element: <MyBatchPage /> },
    { path: 'admin/requests', element: <RequestsPage /> },
    { path: 'admin/gpu-hours', element: <Navigate to="/admin/requests" replace /> },
  ],
  nav: [
    { path: '/admin/users', icon: 'users' },
    { path: '/admin/batches', icon: 'group' },
    { path: '/batches', icon: 'classes' },
    { path: '/admin/requests', icon: 'inbox' },
  ],
};

export const accountPlugin: StudioPlugin = {
  id: 'account',
  routes: [{ path: 'account', element: <AccountPage /> }],
  nav: [{ path: '/account', icon: 'person' }],
};
