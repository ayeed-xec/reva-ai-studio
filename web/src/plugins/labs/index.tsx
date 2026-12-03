import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const LabListPage = lazy(() => import('./LabListPage'));
const LabPage = lazy(() => import('./LabPage'));
const LabBuilderPage = lazy(() => import('./LabBuilderPage'));
const LabEditorPage = lazy(() => import('./LabEditorPage'));
const LiveClassPage = lazy(() => import('./LiveClassPage'));
const LibraryPage = lazy(() => import('./LibraryPage'));
const LibraryLabPage = lazy(() => import('./LibraryLabPage'));
const LibraryComparePage = lazy(() => import('./LibraryComparePage'));
const LibraryAdminPage = lazy(() => import('./LibraryAdminPage'));

export const labsPlugin: StudioPlugin = {
  id: 'labs',
  routes: [
    { path: 'labs', element: <LabListPage /> },
    { path: 'labs/:assignmentId', element: <LabPage /> },
    { path: 'teaching/labs', element: <LabBuilderPage /> },
    { path: 'teaching/labs/:labId', element: <LabEditorPage /> },
    { path: 'teaching/class-sessions/:sessionId/live', element: <LiveClassPage /> },
    { path: 'teaching/library', element: <LibraryPage /> },
    { path: 'teaching/library/:libraryId', element: <LibraryLabPage /> },
    { path: 'teaching/library/:libraryId/compare', element: <LibraryComparePage /> },
    { path: 'admin/library', element: <LibraryAdminPage /> },
  ],
  nav: [
    { path: '/labs', icon: 'model' },
    { path: '/teaching/labs', icon: 'model' },
    { path: '/teaching/library', icon: 'audit' },
    { path: '/admin/library', icon: 'releases' },
  ],
};
