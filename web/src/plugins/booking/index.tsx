import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const BookGpuPage = lazy(() => import('./BookGpuPage'));
const ResearchHomePage = lazy(() => import('./ResearchHomePage'));
const AllocationPage = lazy(() => import('./AllocationPage'));

export const bookingPlugin: StudioPlugin = {
  id: 'booking',
  routes: [
    { path: 'booking', element: <BookGpuPage /> },
    { path: 'research', element: <ResearchHomePage /> },
    { path: 'admin/allocation', element: <AllocationPage /> },
  ],
  nav: [
    { path: '/booking', icon: 'calendar' },
    { path: '/research', icon: 'gpu' },
    { path: '/admin/allocation', icon: 'gpu' },
  ],
};
