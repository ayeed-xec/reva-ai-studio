import { useQuery } from '@tanstack/react-query';
import { NoBatchState } from '../../shell/NoBatch';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { taughtCohortsQuery } from './api';
import { TermOverview } from './TermOverview';

export default function MyBatchesPage() {
  const cohorts = useQuery(taughtCohortsQuery);
  return (
    <>
      <PageHead title="My batches" subtitle="Open a batch to see its students and labs, or to import its class list." />
      <QueryStatus query={cohorts} loading="Loading your batches" failure="Your batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <NoBatchState />
          ) : (
            <TermOverview caption="My batches" cohorts={list} linkTo={(cohort) => `/batches/${cohort.id}`} withLabs />
          )
        }
      </QueryStatus>
    </>
  );
}
