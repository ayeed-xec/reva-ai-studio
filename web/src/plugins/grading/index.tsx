import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const GradesPage = lazy(() => import('./GradesPage'));
const SubmitPage = lazy(() => import('./SubmitPage'));
const ReviewPage = lazy(() => import('./ReviewPage'));
const ReviewAssignmentPage = lazy(() => import('./ReviewAssignmentPage'));

export const gradingPlugin: StudioPlugin = {
  id: 'grading',
  routes: [
    { path: 'grading', element: <GradesPage /> },
    { path: 'grading/assignments/:assignmentId', element: <SubmitPage /> },
    { path: 'grading/review', element: <ReviewPage /> },
    { path: 'grading/review/:assignmentId', element: <ReviewAssignmentPage /> },
  ],
  nav: [
    { path: '/grading', icon: 'releases' },
    { path: '/grading/review', icon: 'users' },
  ],
};
