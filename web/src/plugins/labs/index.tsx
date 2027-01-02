import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';
import { findLabs } from './find';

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
  find: findLabs,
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
    { path: '/labs', icon: 'flask' },
    { path: '/teaching/labs', icon: 'build' },
    { path: '/teaching/library', icon: 'library' },
    { path: '/admin/library', icon: 'shelf' },
  ],
};
