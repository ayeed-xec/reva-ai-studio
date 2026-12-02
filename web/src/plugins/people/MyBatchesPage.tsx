import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { taughtCohortsQuery } from './api';
import { TermOverview } from './TermOverview';

export default function MyBatchesPage() {
  const cohorts = useQuery(taughtCohortsQuery);
  return (
    <>
      <PageHead
        title="My batches: teaching this term"
        subtitle="The batches you teach, their students and the labs published to them. Open a batch to import its class list."
      />
      <QueryStatus query={cohorts} loading="Loading your batches" failure="Your batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="You have no batches yet"
              detail="The AI Lab administrators set up your batches. Tell them the batch name and year, and it will appear here."
            />
          ) : (
            <TermOverview caption="My batches" cohorts={list} linkTo={(cohort) => `/batches/${cohort.id}`} />
          )
        }
      </QueryStatus>
    </>
  );
}
