import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const OverviewPage = lazy(() => import('./OverviewPage'));
const ServersPage = lazy(() => import('./nodes/ServersPage'));
const ServerPage = lazy(() => import('./nodes/ServerPage'));
const SpacesPage = lazy(() => import('./namespaces/SpacesPage'));
const AlertsPage = lazy(() => import('./monitoring/AlertsPage'));
const ProblemsPage = lazy(() => import('./troubleshoot/ProblemsPage'));
const ProgramPage = lazy(() => import('./troubleshoot/ProgramPage'));
const SessionsPage = lazy(() => import('./sessions/SessionsPage'));
const StoragePage = lazy(() => import('./storage/StoragePage'));
const HistoryPage = lazy(() => import('./actions/HistoryPage'));
const RunbooksPage = lazy(() => import('./runbooks/RunbooksPage'));
const ModelsPage = lazy(() => import('./models/ModelsPage'));
const AddModelPage = lazy(() => import('./models/AddModelPage'));
const ServingPage = lazy(() => import('./serving/ServingPage'));

export const clusteropsPlugin: StudioPlugin = {
  id: 'clusterops',
  routes: [
    { path: 'clusterops', element: <OverviewPage /> },
    { path: 'clusterops/servers', element: <ServersPage /> },
    { path: 'clusterops/servers/:name', element: <ServerPage /> },
    { path: 'clusterops/spaces', element: <SpacesPage /> },
    { path: 'clusterops/sessions', element: <SessionsPage /> },
    { path: 'clusterops/storage', element: <StoragePage /> },
    { path: 'clusterops/alerts', element: <AlertsPage /> },
    { path: 'clusterops/problems', element: <ProblemsPage /> },
    { path: 'clusterops/problems/:namespace/:name', element: <ProgramPage /> },
    { path: 'clusterops/history', element: <HistoryPage /> },
    { path: 'clusterops/runbooks', element: <RunbooksPage /> },
    { path: 'clusterops/models', element: <ModelsPage /> },
    { path: 'clusterops/models/add', element: <AddModelPage /> },
    { path: 'clusterops/serving', element: <ServingPage /> },
  ],
  nav: [{ path: '/clusterops', icon: 'server' }],
};
