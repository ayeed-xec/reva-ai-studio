import { answerOf, studioApi } from '../../api/client';
import type { FindSource } from '../../shell/plugin';

export const findPeople: readonly FindSource[] = [
  {
    path: '/admin/users',
    title: 'People',
    one: 'a person',
    key: ['people', 'users'],
    load: async () =>
      (await answerOf(studioApi.GET('/api/people/users'))).users.map((person) => ({
        label: person.display_name,
        detail: person.username ?? undefined,
        to: `/admin/users?person=${encodeURIComponent(person.id)}`,
      })),
  },
];
