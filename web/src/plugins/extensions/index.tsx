import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const AddonsPage = lazy(() => import('./AddonsPage'));
const AddonFramePage = lazy(() => import('./AddonFramePage'));
const ManageAddonsPage = lazy(() => import('./ManageAddonsPage'));

export const extensionsPlugin: StudioPlugin = {
  id: 'extensions',
  routes: [
    { path: 'addons', element: <AddonsPage /> },
    { path: 'addons/:extensionId/*', element: <AddonFramePage /> },
    { path: 'admin/addons', element: <ManageAddonsPage /> },
  ],
  nav: [
    { path: '/addons', icon: 'releases' },
    { path: '/admin/addons', icon: 'settings' },
  ],
};
