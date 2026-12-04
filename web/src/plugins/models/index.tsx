import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const ModelsPage = lazy(() => import('./ModelsPage'));
const ModelPage = lazy(() => import('./ModelPage'));

export const modelsPlugin: StudioPlugin = {
  id: 'models',
  routes: [
    { path: 'my-models', element: <ModelsPage /> },
    { path: 'my-models/:id', element: <ModelPage /> },
  ],
  nav: [{ path: '/my-models', icon: 'model' }],
};
