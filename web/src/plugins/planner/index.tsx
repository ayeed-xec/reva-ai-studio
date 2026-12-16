import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const BookingPage = lazy(() => import('./BookingPage'));
const CalendarPage = lazy(() => import('./CalendarPage'));
const PracticePage = lazy(() => import('./PracticePage'));
const GpuPlanningPage = lazy(() => import('./GpuPlanningPage'));

export const plannerPlugin: StudioPlugin = {
  id: 'planner',
  routes: [
    { path: 'planner/booking', element: <BookingPage /> },
    { path: 'planner/calendar', element: <CalendarPage /> },
    { path: 'planner/practice', element: <PracticePage /> },
    { path: 'admin/settings/gpu', element: <GpuPlanningPage /> },
  ],
  nav: [
    { path: '/planner/booking', icon: 'timetable' },
    { path: '/planner/calendar', icon: 'week' },
    { path: '/planner/practice', icon: 'play' },
    { path: '/admin/settings/gpu', icon: 'slices' },
  ],
};
