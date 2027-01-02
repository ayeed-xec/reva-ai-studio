import type { FindSource } from '../../shell/plugin';
import { topicOf } from '../../shell/programme';
import { answerOf, studioApi } from '../../api/client';

export const findLabs: readonly FindSource[] = [
  {
    path: '/labs',
    title: 'Labs',
    one: 'a lab',
    key: ['labs', 'assigned'],
    load: async () =>
      (await answerOf(studioApi.GET('/api/labs/assigned'))).labs.map((lab) => ({
        label: lab.title,
        detail: topicOf(lab.slug)?.topic,
        to: `/labs/${lab.assignment_id}`,
      })),
  },
  {
    path: '/teaching/labs',
    title: 'Labs you build',
    one: 'a lab you build',
    key: ['labs', 'mine'],
    load: async () =>
      (await answerOf(studioApi.GET('/api/labs/labs'))).labs.map((lab) => ({
        label: lab.title,
        detail: topicOf(lab.slug)?.topic,
        words: lab.slug,
        to: `/teaching/labs/${lab.id}`,
      })),
  },
];
