import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const ExperimentsPage = lazy(() => import('./ExperimentsPage'));
const NewJobPage = lazy(() => import('./NewJobPage'));
const WholeGpuRequestPage = lazy(() => import('./WholeGpuRequestPage'));
const WholeGpuApprovalsPage = lazy(() => import('./WholeGpuApprovalsPage'));
const WaitingJobsPage = lazy(() => import('./WaitingJobsPage'));

export const queuePlugin: StudioPlugin = {
  id: 'queue',
  routes: [
    { path: 'experiments', element: <ExperimentsPage /> },
    { path: 'experiments/new', element: <NewJobPage /> },
    { path: 'experiments/whole-gpu', element: <WholeGpuRequestPage /> },
    { path: 'admin/whole-gpu', element: <WholeGpuApprovalsPage /> },
    { path: 'admin/training-queue', element: <WaitingJobsPage /> },
  ],
  nav: [
    { path: '/experiments', icon: 'gpu' },
    { path: '/admin/whole-gpu', icon: 'calendar' },
    { path: '/admin/training-queue', icon: 'gpu' },
  ],
};
