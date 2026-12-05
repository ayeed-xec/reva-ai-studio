import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const ResearchHomePage = lazy(() => import('./ResearchHomePage'));
const AllocationPage = lazy(() => import('./AllocationPage'));

export const bookingPlugin: StudioPlugin = {
  id: 'booking',
  routes: [
    { path: 'research', element: <ResearchHomePage /> },
    { path: 'admin/allocation', element: <AllocationPage /> },
  ],
  nav: [
    { path: '/research', icon: 'calendar' },
    { path: '/admin/allocation', icon: 'gpu' },
  ],
};
