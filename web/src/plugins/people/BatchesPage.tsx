import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { cohortsQuery } from './api';
import { NewBatchForm } from './NewBatchForm';
import { TermOverview } from './TermOverview';

function focusNewBatch() {
  document.querySelector<HTMLInputElement>('form[aria-label="New batch"] input')?.focus();
}

export default function BatchesPage() {
  const cohorts = useQuery(cohortsQuery);
  return (
    <>
      <PageHead
        title="Batches: teaching this term"
        subtitle="Each batch with its students, teachers and labs. Open a batch to add teachers or import its class list."
      />
      <QueryStatus query={cohorts} loading="Loading the batches" failure="The batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No batches yet"
              detail="Create a batch, then add its teachers and import its class list."
              action={
                <Button variant="primary" onClick={focusNewBatch}>
                  Create a batch
                </Button>
              }
            />
          ) : (
            <TermOverview caption="Batches" cohorts={list} linkTo={(cohort) => `/admin/batches/${cohort.id}`} />
          )
        }
      </QueryStatus>
      <NewBatchForm />
    </>
  );
}
