import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { AiWrittenPanel } from './AiWrittenPanel';
import { taughtCohortQuery, type CohortSummary } from './api';
import { cohortSubtitle, facultyNames } from './describe';
import { EnrolmentTable } from './EnrolmentTable';
import { useLabsOfBatches } from './labsOfBatches';
import { RosterImport } from './RosterImport';
import { TutorPanel } from './TutorPanel';
import { useCanImport } from './useTeachingRole';

const moment = new Intl.DateTimeFormat('en-IN', { weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', hour12: false });

function BatchLabs({ cohort }: { cohort: CohortSummary }) {
  const { byBatch, available } = useLabsOfBatches();
  if (!available) {
    return null;
  }
  const labs = byBatch.get(cohort.id) ?? [];
  return (
    <Panel title="Labs published to this batch" flush>
      <div className="p-4">
        {labs.length === 0 ? (
          <div className="flex flex-wrap items-center justify-between gap-3">
            <p className="text-sm text-muted">No lab is published to this batch yet.</p>
            <ButtonLink variant="primary" to="/teaching/labs">
              Publish a lab
            </ButtonLink>
          </div>
        ) : (
          <Table
            caption={`Labs published to ${cohort.name}`}
            rows={labs}
            rowKey={(lab) => `${lab.lab}-${lab.dueAt}`}
            columns={[
              { header: 'Lab', cell: (lab) => lab.title },
              { header: 'Opens', cell: (lab) => moment.format(new Date(lab.opensAt)) },
              { header: 'Due', cell: (lab) => moment.format(new Date(lab.dueAt)) },
            ]}
          />
        )}
      </div>
    </Panel>
  );
}

function ClassList({ cohort, enrolments }: { cohort: CohortSummary; enrolments: Parameters<typeof EnrolmentTable>[0]['enrolments'] }) {
  const canImport = useCanImport(cohort.faculty);
  return (
    <>
      {canImport ? (
        <RosterImport cohort={cohort} route="teaching" />
      ) : (
        <p className="text-sm text-muted">You can see this class list but not change it. The teacher of this batch imports it.</p>
      )}
      <EnrolmentTable
        batch={cohort.name}
        enrolments={enrolments}
        emptyDetail={
          canImport
            ? 'Choose your class list (CSV) above to add the students of this batch.'
            : 'The teacher of this batch has not imported the class list yet.'
        }
      />
    </>
  );
}

export default function MyBatchPage() {
  const { cohortId = '' } = useParams();
  const roster = useQuery(taughtCohortQuery(cohortId));
  return (
    <QueryStatus query={roster} loading="Loading the batch" failure="The batch could not be loaded">
      {({ cohort, enrolments }) => (
        <>
          <PageHead
            title={cohort.name}
            subtitle={`${cohortSubtitle(cohort)} · Taught by ${facultyNames(cohort.faculty)}`}
            actions={<ButtonLink to="/batches">My batches</ButtonLink>}
          />
          <ClassList cohort={cohort} enrolments={enrolments} />
          <BatchLabs cohort={cohort} />
          <TutorPanel batch={cohort.id} batchName={cohort.name} />
          <AiWrittenPanel batch={cohort.id} batchName={cohort.name} />
        </>
      )}
    </QueryStatus>
  );
}
