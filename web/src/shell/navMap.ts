export type MenuRole = 'student' | 'mentor' | 'admin' | 'researcher';

export const teachingGroup = 'Teaching';
export const personalGroup = 'Personal';
export const advancedGroup = 'Advanced';

export const menuGroups = [null, teachingGroup, personalGroup, advancedGroup] as const;

export interface MenuPage {
  path: string;
  label: string;
  words?: string;
}

export interface MenuItem {
  label: string;
  pages: readonly MenuPage[];
  group?: Exclude<(typeof menuGroups)[number], null>;
}

export const accountPath = '/account';

const searchWords: Partial<Record<string, string>> = {
  '/admin/settings/sign-in': 'password microsoft entra sso login',
  '/admin/settings': 'settings help contact administrators',
  '/admin/notifications/templates': 'email templates',
  '/admin/notifications/deliveries': 'email log failed',
  '/admin/requests': 'requests approve reject',
  '/admin/access': 'roles access rights',
  '/admin/settings/connections': 'jupyter model server cluster status',
  '/admin/settings/features': 'turn on off',
  '/access-keys': 'api key opencode token',
  '/grading': 'marks results submit feedback',
  '/grading/review': 'marks submissions grade release',
  '/planner/practice': 'gpu time request extra',
  '/planner/booking': 'schedule calendar class',
  '/reports/weekly': 'attendance excel pdf',
  '/admin/users': 'users students faculty accounts',
  '/admin/budgets': 'limits tokens',
  '/settings/notifications': 'email quiet hours',
  '/messages': 'inbox news',
  '/chat': 'assistant ask help',
  '/batches': 'students class',
};

const page = (path: string, label: string): MenuPage => {
  const words = searchWords[path];
  return words === undefined ? { path, label } : { path, label, words };
};

const home = page('/', 'Home');
const myAccount: MenuItem = {
  label: 'My account',
  pages: [
    page(accountPath, 'My account'),
    page('/messages', 'My messages'),
    page('/settings/notifications', 'My notifications'),
  ],
};

const accessKeys = page('/access-keys', 'Access keys');
const myAccountWithKeys: MenuItem = { ...myAccount, pages: [...myAccount.pages, accessKeys] };

const practiceRequests: MenuPage[] = [page('/planner/practice', 'Practice requests')];
const timetableAndBooking: MenuPage[] = [page('/planner/booking', 'Timetable and booking')];
const liveClass: MenuPage[] = [page('/planner/live', 'Live class')];
const gpuCalendar: MenuPage[] = [page('/planner/calendar', 'GPU calendar')];

const studentMenu: readonly MenuItem[] = [
  { label: 'Home', pages: [home] },
  { label: 'My labs', pages: [page('/labs', 'My labs')] },
  { label: 'My notebooks', pages: [page('/notebooks', 'My notebooks')] },
  { label: 'My grades', pages: [page('/grading', 'My grades')] },
  { label: 'Practice requests', pages: practiceRequests },
  { label: 'AI chat', pages: [page('/chat', 'AI chat')] },
  myAccountWithKeys,
];

const mentorMenu: readonly MenuItem[] = [
  { label: 'Home', pages: [home] },
  {
    label: 'My batches',
    pages: [page('/batches', 'My batches'), page('/notebooks/students', 'Student notebooks')],
  },
  {
    label: 'Build labs',
    pages: [page('/teaching/labs', 'Build labs'), page('/teaching/library', 'Lab library')],
  },
  { label: 'Timetable and booking', pages: timetableAndBooking },
  { label: 'Live class', pages: liveClass },
  { label: 'Grading', pages: [page('/grading/review', 'Grading')] },
  {
    label: 'Reports',
    pages: [
      page('/reports/weekly', 'Weekly report'),
      page('/reports/analytics', 'Class analytics'),
      page('/teaching/usage', 'Batch usage'),
      page('/insights', 'Insights'),
    ],
  },
  myAccountWithKeys,
];

const adminMenu: readonly MenuItem[] = [
  { label: 'Overview', pages: [home] },
  { label: 'Approvals', pages: [page('/admin/requests', 'Approvals')] },
  { label: 'GPU calendar', pages: gpuCalendar },
  {
    label: 'People and batches',
    pages: [page('/admin/users', 'People'), page('/admin/batches', 'Batches')],
  },
  {
    label: 'AI models',
    pages: [
      page('/admin/models', 'Models people can use'),
      page('/models', 'Available models'),
      accessKeys,
      page('/admin/access-keys', "Everyone's access keys"),
      page('/usage', 'My usage'),
      page('/datasets', 'Datasets'),
      page('/finetune', 'Fine-tune a model'),
    ],
  },
  {
    label: 'Reports',
    pages: [
      page('/reports/weekly', 'Weekly report'),
      page('/reports/analytics', 'Class analytics'),
      page('/admin/usage', 'Token usage'),
      page('/teaching/usage', 'Batch usage'),
      page('/insights', 'Insights'),
      page('/admin/monitoring', 'GPU overview'),
    ],
  },
  {
    label: 'Settings',
    pages: [
      page('/admin/settings', 'General'),
      page('/admin/settings/gpu', 'GPU and planning'),
      page('/admin/budgets', 'Token budgets'),
      page('/admin/gateway', 'Class model limits'),
      page('/admin/settings/access-keys', 'Access key rules'),
      page('/admin/notifications/templates', 'Notification messages'),
      page('/admin/notifications/deliveries', 'Sent notifications'),
      page('/admin/settings/sign-in', 'Sign-in'),
      page('/admin/datasets', 'Dataset storage'),
      page('/admin/library', 'Manage lab library'),
      page('/admin/backups', 'Backups'),
    ],
  },
  { label: 'Audit log', pages: [page('/admin/audit', 'Audit log')] },
  {
    label: 'Research',
    pages: [page('/admin/allocation', 'GPU bookings'), page('/admin/training-queue', 'Training queue')],
  },
  { label: 'Cluster console', pages: [page('/clusterops', 'Cluster console')], group: advancedGroup },
  { label: 'Role permissions', pages: [page('/admin/access', 'Role permissions')], group: advancedGroup },
  { label: 'Connections', pages: [page('/admin/settings/connections', 'Connections')], group: advancedGroup },
  { label: 'Features', pages: [page('/admin/settings/features', 'Features')], group: advancedGroup },
];

const researcherMenu: readonly MenuItem[] = [
  { label: 'Home', pages: [home] },
  { label: 'Book a GPU', pages: [page('/research', 'Book a GPU')] },
  { label: 'Training jobs', pages: [page('/experiments', 'Training jobs')] },
  { label: 'My models', pages: [page('/my-models', 'My models')] },
  { label: 'Fine-tune', pages: [page('/finetune', 'Fine-tune a model')] },
  { label: 'My notebooks', pages: [page('/notebooks', 'My notebooks')] },
  { label: 'Datasets', pages: [page('/datasets', 'Datasets')] },
  { label: 'AI chat', pages: [page('/chat', 'AI chat')] },
  {
    label: 'AI models',
    pages: [page('/models', 'Available models'), accessKeys, page('/usage', 'My usage')],
  },
  myAccount,
];

export const menus: Readonly<Record<MenuRole, readonly MenuItem[]>> = {
  student: studentMenu,
  mentor: mentorMenu,
  admin: adminMenu,
  researcher: researcherMenu,
};

export function menuRoleOf(roles: readonly string[]): MenuRole {
  if (roles.includes('Admin')) {
    return 'admin';
  }
  if (roles.includes('Faculty') || roles.includes('Management')) {
    return 'mentor';
  }
  return roles.includes('Researcher') ? 'researcher' : 'student';
}

export const removedPaths: readonly string[] = ['/addons', '/admin/addons', '/releases', '/gpu-hours', '/endorse-hours'];

export const researcherPhasePlugins: readonly string[] = ['booking', 'kaggle', 'models', 'queue'];

export const navPlaces: readonly MenuPage[] = [
  ...new Map(
    Object.values(menus)
      .flatMap((items) => items.flatMap((item) => item.pages))
      .map((place) => [place.path, place] as const),
  ).values(),
];
