import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const FinetunePage = lazy(() => import('./FinetunePage'));
const NewRunPage = lazy(() => import('./NewRunPage'));
const RunPage = lazy(() => import('./RunPage'));

export const finetunePlugin: StudioPlugin = {
  id: 'finetune',
  routes: [
    { path: 'finetune', element: <FinetunePage /> },
    { path: 'finetune/new', element: <NewRunPage /> },
    { path: 'finetune/runs/:id', element: <RunPage /> },
  ],
  nav: [{ path: '/finetune', icon: 'model' }],
};
