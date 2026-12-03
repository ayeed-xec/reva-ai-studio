import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const LabListPage = lazy(() => import('./LabListPage'));
const LabPage = lazy(() => import('./LabPage'));
const LabBuilderPage = lazy(() => import('./LabBuilderPage'));
const LabEditorPage = lazy(() => import('./LabEditorPage'));
const LiveClassPage = lazy(() => import('./LiveClassPage'));

export const labsPlugin: StudioPlugin = {
  id: 'labs',
  routes: [
    { path: 'labs', element: <LabListPage /> },
    { path: 'labs/:assignmentId', element: <LabPage /> },
    { path: 'teaching/labs', element: <LabBuilderPage /> },
    { path: 'teaching/labs/:labId', element: <LabEditorPage /> },
    { path: 'teaching/class-sessions/:sessionId/live', element: <LiveClassPage /> },
  ],
  nav: [
    { path: '/labs', icon: 'model' },
    { path: '/teaching/labs', icon: 'model' },
  ],
};
