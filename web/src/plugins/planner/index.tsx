import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const BookingPage = lazy(() => import('./BookingPage'));
const CalendarPage = lazy(() => import('./CalendarPage'));
const PracticePage = lazy(() => import('./PracticePage'));

export const plannerPlugin: StudioPlugin = {
  id: 'planner',
  routes: [
    { path: 'planner/booking', element: <BookingPage /> },
    { path: 'planner/calendar', element: <CalendarPage /> },
    { path: 'planner/practice', element: <PracticePage /> },
  ],
  nav: [
    { path: '/planner/booking', icon: 'timetable' },
    { path: '/planner/calendar', icon: 'week' },
    { path: '/planner/practice', icon: 'play' },
  ],
};
