import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { cohortsQuery } from './api';
import { NewBatchForm } from './NewBatchForm';
import { TermOverview } from './TermOverview';

export default function BatchesPage() {
  const cohorts = useQuery(cohortsQuery);
  const [adding, setAdding] = useState(false);
  const start = () => {
    setAdding(true);
  };
  return (
    <>
      <PageHead
        title="Batches"
        subtitle="Open a batch to add its teachers or import its class list."
        actions={
          adding || cohorts.data?.length === 0 ? null : (
            <Button variant="primary" onClick={start}>
              New batch
            </Button>
          )
        }
      />
      {adding ? (
        <NewBatchForm
          onClose={() => {
            setAdding(false);
          }}
        />
      ) : null}
      <QueryStatus query={cohorts} loading="Loading the batches" failure="The batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No batches yet"
              detail="Create a batch, then add its teachers and import its class list."
              action={
                adding ? undefined : (
                  <Button variant="primary" onClick={start}>
                    Create a batch
                  </Button>
                )
              }
            />
          ) : (
            <TermOverview caption="Batches" cohorts={list} linkTo={(cohort) => `/admin/batches/${cohort.id}`} />
          )
        }
      </QueryStatus>
    </>
  );
}
