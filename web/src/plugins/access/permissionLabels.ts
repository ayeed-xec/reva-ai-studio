export const permissionGroups = [
  'Learning',
  'Teaching',
  'Grading',
  'GPU booking',
  'People',
  'Administration',
  'Cluster',
] as const;

export type PermissionGroup = (typeof permissionGroups)[number];

export interface PermissionLabel {
  label: string;
  group: PermissionGroup;
  fullControl?: true;
}

const clusterControl = 'Full control of the GPU cluster';

export const permissionLabels: Readonly<Record<string, PermissionLabel>> = {
  'shell.navigate': { label: 'Open the studio and use its menu', group: 'Learning' },
  'chat.use': { label: 'Chat with the class model', group: 'Learning' },
  'gateway.use': { label: 'Use the class model from notebooks and the playground', group: 'Learning' },
  'gateway.use_research_models': { label: 'Use the research models in chat, the playground or with an access key', group: 'Learning' },
  'gateway.view_own_usage': { label: 'See your own AI token usage and budget', group: 'Learning' },
  'labs.open': { label: 'Open labs published to your batches', group: 'Learning' },
  'notebooks.open': { label: 'Open the notebook for a lab', group: 'Learning' },
  'grading.submit': { label: 'Submit your work for grading', group: 'Learning' },
  'notifications.set_preferences': { label: 'Choose which notifications you get', group: 'Learning' },
  'releases.view': { label: 'See what is new in the studio', group: 'Learning' },
  'datasets.use': { label: 'Add datasets, use them in notebooks and import from OneDrive', group: 'Learning' },
  'kaggle.use': { label: 'Connect their own Kaggle account and import Kaggle datasets', group: 'Learning' },
  'kaggle.gpu': { label: 'Run notebooks on their own Kaggle GPU quota', group: 'Learning' },
  'datasets.store_more': { label: 'Keep the larger researcher amount of dataset storage', group: 'Learning' },
  'labs.create': { label: 'Create labs', group: 'Teaching' },
  'datasets.publish': { label: 'Add datasets to the AI Lab library and hide shared datasets', group: 'Teaching' },
  'gateway.view_batch_usage': { label: 'See the AI token usage of the batches you teach', group: 'Teaching' },
  'labs.author': { label: 'Edit labs and make new versions', group: 'Teaching' },
  'labs.publish': { label: 'Publish labs to a batch', group: 'Teaching' },
  'labs.manage_team': { label: 'Choose who teaches a lab', group: 'Teaching' },
  'labs.browse_library': { label: 'Browse the lab library and copy labs from it', group: 'Teaching' },
  'labs.edit_library': { label: 'Edit library labs, save new versions and restore old ones', group: 'Teaching' },
  'people.view_own_cohorts': { label: 'See the batches you teach', group: 'Teaching' },
  'people.view_roster': { label: 'See the list of students in a batch', group: 'Teaching' },
  'people.import_roster': { label: 'Import the list of students in a batch', group: 'Teaching' },
  'notebooks.view_student_versions': {
    label: 'See the saved notebook versions of students in batches you teach',
    group: 'Teaching',
  },
  'people.list_faculty': { label: 'Look up faculty to add to a lab or batch', group: 'Teaching' },
  'people.teach': { label: 'Be put on a lab or batch teaching team and appear in the mentor list', group: 'Teaching' },
  'grading.review': { label: 'Review submissions and change scores', group: 'Grading' },
  'grading.release': { label: 'Release grades to students', group: 'Grading' },
  'grading.extend': { label: 'Give a student more time', group: 'Grading' },
  'planner.view': { label: 'See the GPU calendar and lab turns', group: 'GPU booking' },
  'planner.book': { label: 'Book labs and semester timetables on the GPU calendar', group: 'GPU booking' },
  'planner.request': { label: 'Ask for practice, catch-up or personal GPU time', group: 'GPU booking' },
  'planner.manage': {
    label: 'Block time, approve requests and change planner settings',
    group: 'GPU booking',
    fullControl: true,
  },
  'booking.book_card': { label: 'Book a share of a whole GPU card', group: 'GPU booking' },
  'booking.book_lab_card': { label: 'Book the lab GPU card for a class', group: 'GPU booking' },
  'booking.book_researcher_slice': { label: 'Book a GPU share for research', group: 'GPU booking' },
  'booking.queue_job': { label: 'Use add-ons that queue research jobs', group: 'GPU booking' },
  'compute.research': { label: 'Use research compute: the researcher model and aiDAPTIV sessions on the cluster', group: 'GPU booking' },
  'compute.research_finetune': { label: 'Run research fine-tuning on the cluster', group: 'GPU booking' },
  'booking.see_sizes': { label: 'See which GPU share sizes can be booked', group: 'GPU booking' },
  'queue.submit': { label: 'Send experiments to the overnight and weekend queue', group: 'GPU booking' },
  'queue.approve_window': { label: 'Approve whole-GPU night and weekend windows', group: 'GPU booking' },
  'booking.manage': {
    label: 'Manage GPU allocation and lending between groups',
    group: 'GPU booking',
    fullControl: true,
  },
  'finetune.inspect_jobs': { label: 'Preview the large-model training job before it runs', group: 'GPU booking' },
  'finetune.open_lab_window': { label: 'Open a class fine-tuning window for a batch', group: 'GPU booking' },
  'finetune.run': { label: 'Fine-tune a small model on the class GPU', group: 'GPU booking' },
  'finetune.run_research': { label: 'Fine-tune research models', group: 'GPU booking' },
  'models.own': { label: 'Add your own models and test them on your booked GPU', group: 'GPU booking' },
  'people.list_users': { label: 'See everyone who has signed in', group: 'People' },
  'people.manage_cohorts': { label: 'Create batches and choose who teaches them', group: 'People' },
  'people.request_compute': { label: 'Ask for more GPU hours', group: 'People' },
  'people.request_batch': { label: 'Ask to be added to a batch', group: 'People' },
  'people.endorse_request': { label: 'Endorse a request for GPU hours', group: 'People' },
  'people.approve_request': { label: 'Approve a request for GPU hours', group: 'People' },
  'admin.configure': {
    label: 'Change studio settings and the models students use',
    group: 'Administration',
    fullControl: true,
  },
  'settings.manage': {
    label: 'Change sign-in and the connections to the cluster and models',
    group: 'Administration',
    fullControl: true,
  },
  'settings.features': { label: 'Turn studio features on and off and set their rules', group: 'Administration' },
  'insights.view': { label: 'See platform insights, with people shown by pseudonym', group: 'Administration' },
  'insights.view_people': { label: 'See people\'s names and emails in insights', group: 'Administration' },
  'insights.weekly_report': { label: 'Download and receive the weekly report', group: 'Administration' },
  'extensions.install': { label: 'Add add-ons to the studio, when the add-on rules allow it', group: 'Administration' },
  'admin.view_audit': { label: 'Read the audit log', group: 'Administration' },
  'admin.view_backups': { label: 'See whether the nightly backups ran', group: 'Administration' },
  'labs.manage_library': { label: 'Upload lab bundles to the lab library and hide labs', group: 'Administration' },
  'gateway.configure': {
    label: 'Set the limits for the class model, see everyone\'s token usage and set token budgets',
    group: 'Administration',
  },
  'monitoring.view': { label: 'Watch the health of the GPUs', group: 'Administration' },
  'monitoring.acknowledge': { label: 'Acknowledge GPU alerts', group: 'Administration' },
  'monitoring.view_usage': { label: 'See who used how many GPU-hours', group: 'Administration' },
  'datasets.oversee': { label: 'Decide dataset storage requests and see storage use', group: 'Administration' },
  'models.review': { label: 'Decide requests to share researchers\' own models', group: 'Administration' },
  'notifications.configure': { label: 'Edit notification wording and read the delivery log', group: 'Administration' },
  'roles.view': { label: 'See roles and who holds them', group: 'Administration' },
  'roles.manage': {
    label: 'Create roles and give them to people',
    group: 'Administration',
    fullControl: true,
  },
  'clusterops.read': { label: `${clusterControl}: see every workload and setting`, group: 'Cluster', fullControl: true },
  'clusterops.write': {
    label: `${clusterControl}: change workloads and settings`,
    group: 'Cluster',
    fullControl: true,
  },
  'clusterops.high_risk': {
    label: `${clusterControl}: take the most dangerous actions`,
    group: 'Cluster',
    fullControl: true,
  },
};

function humanise(key: string): string {
  const words = key.replace(/[._]/g, ' ');
  return words.charAt(0).toUpperCase() + words.slice(1);
}

export function describePermission(key: string): PermissionLabel {
  return permissionLabels[key] ?? { label: humanise(key), group: 'Administration' };
}
