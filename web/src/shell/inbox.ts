import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../api/client';

export const inboxPath = '/messages';

export const inboxQuery = queryOptions({
  queryKey: ['notifications', 'inbox'],
  queryFn: () => answerOf(studioApi.GET('/api/notifications/inbox')),
});
