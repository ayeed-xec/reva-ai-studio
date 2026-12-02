import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const NotebookPage = lazy(() => import('./NotebookPage'));
const NotebooksPage = lazy(() => import('./NotebooksPage'));

export const notebooksPlugin: StudioPlugin = {
  id: 'notebooks',
  routes: [
    { path: 'notebooks', element: <NotebooksPage /> },
    { path: 'notebooks/:labId', element: <NotebookPage /> },
  ],
  nav: [{ path: '/notebooks', icon: 'model' }],
};
