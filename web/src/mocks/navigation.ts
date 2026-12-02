import type { ShellNav } from '../api/client';

export const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', persona: 'student' },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    {
      title: 'Learn',
      entries: [
        { plugin: 'labs', path: '/labs', label: 'Labs' },
        { plugin: 'grading', path: '/submissions', label: 'Submissions' },
      ],
    },
    {
      title: 'Compute',
      entries: [{ plugin: 'booking', path: '/booking', label: 'Book GPU' }],
    },
  ],
};

export const adminNav: ShellNav = {
  person: { display_name: 'Lakshmi Anand', persona: 'admin' },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    {
      title: 'Compute',
      entries: [
        { plugin: 'booking', path: '/admin/allocation', label: 'GPU allocation' },
        { plugin: 'monitoring', path: '/admin/monitoring', label: 'Monitoring' },
      ],
    },
    {
      title: 'People',
      entries: [{ plugin: 'people', path: '/admin/approvals', label: 'Approvals' }],
    },
  ],
};
