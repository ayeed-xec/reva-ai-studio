import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { formatDateTime } from '../../ui/formatDate';
import { EmptyState, ErrorState, LoadingState } from '../../ui/states';
import { Pill } from '../../ui/Pill';
import { liveClassesQuery } from './api';

export default function LiveClassesPage() {
  const classes = useQuery(liveClassesQuery);
  return (
    <>
      <PageHead
        title="Live class"
        subtitle="Labs booked for batches you teach, from last week to two weeks ahead."
      />
      {classes.isPending ? (
        <LoadingState label="Loading your labs" />
      ) : classes.isError ? (
        <ErrorState
          title="Your labs could not be loaded"
          detail={classes.error.message}
          onRetry={() => void classes.refetch()}
        />
      ) : classes.data.length === 0 ? (
        <EmptyState
          title="No booked labs"
          detail="Book a lab in Timetable and booking; it appears here to run live."
        />
      ) : (
        <Table
          caption="Booked labs"
          rows={classes.data}
          rowKey={(item) => item.reservationId}
          columns={[
            {
              header: 'Lab',
              cell: (item) => (
                <Link to={`/planner/live/${item.reservationId}`}>
                  {item.title}
                </Link>
              ),
            },
            { header: 'Starts', cell: (item) => formatDateTime(item.startsAt) },
            { header: 'Ends', cell: (item) => formatDateTime(item.endsAt) },
            {
              header: 'Now',
              cell: (item) =>
                item.running ? <Pill tone="ok">Running</Pill> : <Pill>Not running</Pill>,
            },
          ]}
        />
      )}
    </>
  );
}
