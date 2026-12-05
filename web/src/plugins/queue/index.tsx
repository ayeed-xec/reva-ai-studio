import { lazy } from 'react';
import { Navigate } from 'react-router';
import type { StudioPlugin } from '../../shell/plugin';

const ExperimentsPage = lazy(() => import('./ExperimentsPage'));
const NewJobPage = lazy(() => import('./NewJobPage'));
const WholeGpuRequestPage = lazy(() => import('./WholeGpuRequestPage'));
const WaitingJobsPage = lazy(() => import('./WaitingJobsPage'));

export const queuePlugin: StudioPlugin = {
  id: 'queue',
  routes: [
    { path: 'experiments', element: <ExperimentsPage /> },
    { path: 'experiments/new', element: <NewJobPage /> },
    { path: 'experiments/whole-gpu', element: <WholeGpuRequestPage /> },
    { path: 'admin/whole-gpu', element: <Navigate to="/admin/requests" replace /> },
    { path: 'admin/training-queue', element: <WaitingJobsPage /> },
  ],
  nav: [
    { path: '/experiments', icon: 'jobs' },
    { path: '/admin/training-queue', icon: 'queue' },
  ],
};
