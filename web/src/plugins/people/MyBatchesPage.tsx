import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { taughtCohortsQuery } from './api';
import { CohortTable } from './CohortTable';

export default function MyBatchesPage() {
  const cohorts = useQuery(taughtCohortsQuery);
  return (
    <>
      <PageHead title="My batches" subtitle="The batches you are assigned to teach, and their students." />
      <QueryStatus query={cohorts} loading="Loading your batches" failure="Your batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="You are not assigned to any batch yet"
              detail="Ask the AI Lab administrators to assign you to the batches you teach."
            />
          ) : (
            <CohortTable caption="My batches" cohorts={list} linkTo={(cohort) => `/batches/${cohort.id}`} />
          )
        }
      </QueryStatus>
    </>
  );
}
