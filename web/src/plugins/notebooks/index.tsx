import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const NotebookPage = lazy(() => import('./NotebookPage'));
const NotebooksPage = lazy(() => import('./NotebooksPage'));
const VersionPage = lazy(() => import('./VersionPage'));
const StudentVersionPage = lazy(() =>
  import('./VersionPage').then((module) => ({ default: module.StudentVersionPage })),
);
const ComparePage = lazy(() => import('./ComparePage'));
const StudentVersionsPage = lazy(() => import('./StudentVersionsPage'));
const TeachingPage = lazy(() => import('./TeachingPage'));

export const notebooksPlugin: StudioPlugin = {
  id: 'notebooks',
  routes: [
    { path: 'notebooks', element: <NotebooksPage /> },
    { path: 'notebooks/students', element: <TeachingPage /> },
    { path: 'notebooks/:labId', element: <NotebookPage /> },
    { path: 'notebooks/:labId/versions/:versionId', element: <VersionPage /> },
    { path: 'notebooks/:labId/compare', element: <ComparePage /> },
    { path: 'notebooks/:labId/students/:studentId', element: <StudentVersionsPage /> },
    { path: 'notebooks/:labId/students/:studentId/versions/:versionId', element: <StudentVersionPage /> },
  ],
  nav: [
    { path: '/notebooks', icon: 'notebook' },
    { path: '/notebooks/students', icon: 'notebooks' },
  ],
};
