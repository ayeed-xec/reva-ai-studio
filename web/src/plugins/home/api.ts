import { queryOptions } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';

export const currentUserQuery = queryOptions({
  queryKey: ['home', 'current-user'],
  queryFn: () => answerOf(studioApi.GET('/api/auth/me')),
  staleTime: 60 * 1000,
});
