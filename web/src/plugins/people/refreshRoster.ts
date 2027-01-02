import type { QueryClient } from '@tanstack/react-query';
import { cohortQuery, cohortsQuery, taughtCohortQuery, taughtCohortsQuery, usersQuery } from './api';

export function refreshRoster(client: QueryClient, cohort: string) {
  return Promise.all(
    [
      cohortQuery(cohort).queryKey,
      cohortsQuery.queryKey,
      taughtCohortQuery(cohort).queryKey,
      taughtCohortsQuery.queryKey,
      usersQuery.queryKey,
    ].map((queryKey) => client.invalidateQueries({ queryKey })),
  );
}
