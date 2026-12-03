import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const DatasetsPage = lazy(() => import('./DatasetsPage'));
const NewDatasetPage = lazy(() => import('./NewDatasetPage'));
const DatasetPage = lazy(() => import('./DatasetPage'));
const UsagePage = lazy(() => import('./UsagePage'));

export const datasetsPlugin: StudioPlugin = {
  id: 'datasets',
  routes: [
    { path: 'datasets', element: <DatasetsPage /> },
    { path: 'datasets/new', element: <NewDatasetPage /> },
    { path: 'datasets/:id', element: <DatasetPage /> },
    { path: 'admin/datasets', element: <UsagePage /> },
  ],
  nav: [
    { path: '/datasets', icon: 'dataset' },
    { path: '/admin/datasets', icon: 'dataset' },
  ],
};
