import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const ExperimentsPage = lazy(() => import('./ExperimentsPage'));
const NewJobPage = lazy(() => import('./NewJobPage'));
const WholeGpuRequestPage = lazy(() => import('./WholeGpuRequestPage'));
const WholeGpuApprovalsPage = lazy(() => import('./WholeGpuApprovalsPage'));

export const queuePlugin: StudioPlugin = {
  id: 'queue',
  routes: [
    { path: 'experiments', element: <ExperimentsPage /> },
    { path: 'experiments/new', element: <NewJobPage /> },
    { path: 'experiments/whole-gpu', element: <WholeGpuRequestPage /> },
    { path: 'admin/whole-gpu', element: <WholeGpuApprovalsPage /> },
  ],
  nav: [
    { path: '/experiments', icon: 'gpu' },
    { path: '/admin/whole-gpu', icon: 'calendar' },
  ],
};
