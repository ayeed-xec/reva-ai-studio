export type CardGroupTitle = 'Administration' | 'Teaching' | 'Learning' | 'Research';

export interface Card {
  group: CardGroupTitle;
  permission: string;
  path: string;
  title: string;
  detail: string;
}

export const cardGroups: readonly CardGroupTitle[] = ['Administration', 'Teaching', 'Learning', 'Research'];

export const cards: readonly Card[] = [
  {
    group: 'Administration',
    permission: 'people.list_users',
    path: '/admin/users',
    title: 'Check who can do what',
    detail: 'See everyone, give each person a role, and turn cluster access on or off.',
  },
  {
    group: 'Administration',
    permission: 'people.manage_cohorts',
    path: '/admin/batches',
    title: 'Set up batches',
    detail: 'Create a batch, import its students and choose who teaches it.',
  },
  {
    group: 'Administration',
    permission: 'monitoring.view',
    path: '/admin/monitoring',
    title: 'Watch the GPUs',
    detail: 'See whether the studio has the computing power it needs right now.',
  },
  {
    group: 'Administration',
    permission: 'admin.configure',
    path: '/admin/settings',
    title: 'Change studio settings',
    detail: 'Limits that apply to everyone, such as how much each student can ask the model.',
  },
  {
    group: 'Teaching',
    permission: 'labs.author',
    path: '/teaching/labs',
    title: 'Build or publish a lab',
    detail: 'Write a lab and publish it to a batch so students can open it.',
  },
  {
    group: 'Teaching',
    permission: 'people.view_own_cohorts',
    path: '/batches',
    title: 'See your batches',
    detail: 'Open a batch to see its students.',
  },
  {
    group: 'Teaching',
    permission: 'grading.review',
    path: '/grading/review',
    title: 'Review submissions',
    detail: 'Read what students handed in, change a score and release grades.',
  },
  {
    group: 'Learning',
    permission: 'labs.open',
    path: '/labs',
    title: 'Open your labs',
    detail: 'Start the labs your faculty published to your batch.',
  },
  {
    group: 'Learning',
    permission: 'grading.submit',
    path: '/grading',
    title: 'Submit your work and see your grades',
    detail: 'Hand in a notebook and read the feedback.',
  },
  {
    group: 'Learning',
    permission: 'chat.use',
    path: '/chat',
    title: 'Chat with the class model',
    detail: 'Ask a question about your course. Check important answers yourself.',
  },
  {
    group: 'Learning',
    permission: 'booking.book_student_slice',
    path: '/booking',
    title: 'Book a GPU',
    detail: 'Pick a time for private GPU work on an approved project.',
  },
  {
    group: 'Research',
    permission: 'booking.book_researcher_slice',
    path: '/research',
    title: 'Book a GPU for research',
    detail: 'See your research hours and pick a time.',
  },
  {
    group: 'Research',
    permission: 'finetune.run_research',
    path: '/finetune',
    title: 'Fine-tune a model',
    detail: 'Train a model on your data inside a booked GPU time.',
  },
];

export interface CardSection {
  group: CardGroupTitle;
  cards: readonly Card[];
}

export function cardsFor(permissions: ReadonlySet<string>, openPaths: ReadonlySet<string>): readonly CardSection[] {
  const visible = cards.filter((card) => permissions.has(card.permission) && openPaths.has(card.path));
  return cardGroups
    .map((group) => ({ group, cards: visible.filter((card) => card.group === group) }))
    .filter((section) => section.cards.length > 0);
}

export function nextStepOf(sections: readonly CardSection[]): Card | null {
  return sections.at(0)?.cards.at(0) ?? null;
}
