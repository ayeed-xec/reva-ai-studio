export type NavGroupTitle =
  | 'Learn'
  | 'Teaching'
  | 'Research'
  | 'AI tools'
  | 'People and classes'
  | 'GPUs and models'
  | 'Reports'
  | 'Settings'
  | 'Account and help';

export const navGroupOrder: readonly NavGroupTitle[] = [
  'Learn',
  'Teaching',
  'Research',
  'AI tools',
  'People and classes',
  'GPUs and models',
  'Reports',
  'Settings',
  'Account and help',
];

export interface NavFamily {
  label: string;
  tabsLabel: string;
}

export interface NavPlace {
  path: string;
  group: NavGroupTitle;
  label: string;
  family?: NavFamily;
  tab?: string;
  studentGroup?: NavGroupTitle;
}

const studioSettings: NavFamily = { label: 'Studio settings', tabsLabel: 'Studio settings pages' };
const adminNotifications: NavFamily = { label: 'Notifications', tabsLabel: 'Notification pages' };
const bookingsAndQueue: NavFamily = { label: 'Bookings and queue', tabsLabel: 'Bookings and queue pages' };
const labLibrary: NavFamily = { label: 'Lab library', tabsLabel: 'Lab library pages' };
const manageModels: NavFamily = { label: 'Manage models', tabsLabel: 'Model pages' };

export const navPlaces: readonly NavPlace[] = [
  { path: '/labs', group: 'Learn', label: 'My labs' },
  { path: '/grading', group: 'Learn', label: 'My grades' },
  { path: '/notebooks', group: 'Learn', label: 'My notebooks' },
  { path: '/datasets', group: 'Learn', label: 'Datasets' },
  { path: '/planner/practice', group: 'Learn', label: 'Practice requests' },

  { path: '/batches', group: 'Teaching', label: 'My batches' },
  { path: '/planner/booking', group: 'Teaching', label: 'Timetable and booking' },
  { path: '/teaching/library', group: 'Teaching', label: 'Lab library', family: labLibrary, tab: 'Browse labs' },
  { path: '/teaching/labs', group: 'Teaching', label: 'Build and publish labs' },
  { path: '/grading/review', group: 'Teaching', label: 'Grade work' },
  { path: '/notebooks/students', group: 'Teaching', label: 'Student notebooks' },
  { path: '/teaching/usage', group: 'Teaching', label: 'Batch usage' },
  { path: '/endorse-hours', group: 'Teaching', label: 'GPU time requests' },
  {
    path: '/admin/library',
    group: 'Teaching',
    label: 'Manage lab library',
    family: labLibrary,
    tab: 'Manage the library',
  },

  { path: '/research', group: 'Research', label: 'Book a GPU' },
  { path: '/experiments', group: 'Research', label: 'Training jobs' },
  { path: '/finetune', group: 'Research', label: 'Fine-tune a model', studentGroup: 'Learn' },
  { path: '/gpu-hours', group: 'Research', label: 'Ask for GPU time', studentGroup: 'Learn' },
  { path: '/my-models', group: 'Research', label: 'My models' },

  { path: '/chat', group: 'AI tools', label: 'Chat' },
  { path: '/models', group: 'AI tools', label: 'Available models' },
  { path: '/access-keys', group: 'AI tools', label: 'Access keys' },
  { path: '/usage', group: 'AI tools', label: 'My usage' },

  { path: '/admin/requests', group: 'People and classes', label: 'Requests to approve' },
  { path: '/admin/users', group: 'People and classes', label: 'People' },
  { path: '/admin/batches', group: 'People and classes', label: 'Batches' },
  { path: '/admin/access', group: 'People and classes', label: 'Roles and permissions' },

  { path: '/admin/monitoring', group: 'GPUs and models', label: 'GPU overview' },
  { path: '/planner/calendar', group: 'GPUs and models', label: 'GPU calendar' },
  { path: '/admin/allocation', group: 'GPUs and models', label: 'GPU bookings', family: bookingsAndQueue, tab: 'GPU bookings' },
  {
    path: '/admin/training-queue',
    group: 'GPUs and models',
    label: 'Training queue',
    family: bookingsAndQueue,
    tab: 'Training queue',
  },
  {
    path: '/admin/models',
    group: 'GPUs and models',
    label: 'Models people can use',
    family: manageModels,
    tab: 'Models people can use',
  },
  {
    path: '/admin/gateway',
    group: 'GPUs and models',
    label: 'Class model limits',
    family: manageModels,
    tab: 'Class model limits',
  },
  { path: '/admin/usage', group: 'GPUs and models', label: 'Token usage' },
  { path: '/admin/budgets', group: 'GPUs and models', label: 'Token budgets' },
  { path: '/clusterops', group: 'GPUs and models', label: 'Cluster console (advanced)' },

  { path: '/insights', group: 'Reports', label: 'Insights' },

  { path: '/admin/settings', group: 'Settings', label: 'Limits', family: studioSettings, tab: 'Limits' },
  { path: '/admin/settings/features', group: 'Settings', label: 'Features', family: studioSettings, tab: 'Features' },
  { path: '/admin/settings/sign-in', group: 'Settings', label: 'Sign-in', family: studioSettings, tab: 'Sign-in' },
  {
    path: '/admin/settings/connections',
    group: 'Settings',
    label: 'Connections',
    family: studioSettings,
    tab: 'Connections',
  },
  {
    path: '/admin/notifications/templates',
    group: 'Settings',
    label: 'Notification messages',
    family: adminNotifications,
    tab: 'Messages',
  },
  {
    path: '/admin/notifications/deliveries',
    group: 'Settings',
    label: 'Sent notifications',
    family: adminNotifications,
    tab: 'Sent',
  },
  { path: '/admin/datasets', group: 'Settings', label: 'Dataset storage' },
  { path: '/admin/addons', group: 'Settings', label: 'Manage add-ons' },
  { path: '/admin/audit', group: 'Settings', label: 'Audit log' },

  { path: '/settings/notifications', group: 'Account and help', label: 'My notifications' },
  { path: '/addons', group: 'Account and help', label: 'Add-ons' },
  { path: '/releases', group: 'Account and help', label: "What's new" },
];

const placeByPath = new Map(navPlaces.map((place) => [place.path, place]));

export function placeOf(path: string, learnerOnly = false): NavPlace | undefined {
  const place = placeByPath.get(path);
  if (place?.studentGroup !== undefined && learnerOnly) {
    return { ...place, group: place.studentGroup };
  }
  return place;
}

const researchRoles = new Set(['Researcher', 'Admin']);

export function isLearnerOnly(roles: readonly string[]) {
  return roles.includes('Student') && !roles.some((role) => researchRoles.has(role));
}
