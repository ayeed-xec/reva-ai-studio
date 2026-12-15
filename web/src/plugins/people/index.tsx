import { lazy } from 'react';
import { Navigate } from 'react-router';
import type { StudioPlugin } from '../../shell/plugin';

const UsersPage = lazy(() => import('./UsersPage'));
const BatchesPage = lazy(() => import('./BatchesPage'));
const BatchPage = lazy(() => import('./BatchPage'));
const MyBatchesPage = lazy(() => import('./MyBatchesPage'));
const MyBatchPage = lazy(() => import('./MyBatchPage'));
const GpuHoursPage = lazy(() => import('./GpuHoursPage'));
const EndorseHoursPage = lazy(() => import('./EndorseHoursPage'));
const RequestsPage = lazy(() => import('./RequestsPage'));
const AccountPage = lazy(() => import('./AccountPage'));

export const peoplePlugin: StudioPlugin = {
  id: 'people',
  routes: [
    { path: 'admin/users', element: <UsersPage /> },
    { path: 'admin/batches', element: <BatchesPage /> },
    { path: 'admin/batches/:cohortId', element: <BatchPage /> },
    { path: 'batches', element: <MyBatchesPage /> },
    { path: 'batches/:cohortId', element: <MyBatchPage /> },
    { path: 'admin/requests', element: <RequestsPage /> },
    { path: 'account', element: <AccountPage /> },
    { path: 'admin/gpu-hours', element: <Navigate to="/admin/requests" replace /> },
  ],
  nav: [
    { path: '/admin/users', icon: 'users' },
    { path: '/admin/batches', icon: 'group' },
    { path: '/batches', icon: 'classes' },
    { path: '/admin/requests', icon: 'inbox' },
    { path: '/account', icon: 'users' },
  ],
};

export const retiredPeoplePlugin: StudioPlugin = {
  id: 'people',
  routes: [
    { path: 'gpu-hours', element: <GpuHoursPage /> },
    { path: 'endorse-hours', element: <EndorseHoursPage /> },
  ],
  nav: [
    { path: '/gpu-hours', icon: 'clock' },
    { path: '/endorse-hours', icon: 'thumb' },
  ],
};
