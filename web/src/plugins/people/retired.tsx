import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const GpuHoursPage = lazy(() => import('./GpuHoursPage'));
const EndorseHoursPage = lazy(() => import('./EndorseHoursPage'));

export const retiredPeoplePlugin: StudioPlugin = {
  id: 'people',
  routes: [
    { path: 'gpu-hours', element: <GpuHoursPage /> },
    { path: 'endorse-hours', element: <EndorseHoursPage /> },
  ],
  nav: [
    { path: '/gpu-hours', icon: 'clock' },
    { path: '/endorse-hours', icon: 'thumb' },
  ],
};
