import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { LoadingState } from '../../ui/states';
import { AddStudent } from './AddStudent';
import { RemoveStudent } from './RemoveStudent';
import { AiWrittenPanel } from './AiWrittenPanel';
import { taughtCohortQuery, type CohortSummary } from './api';
import { byNextDue, moment } from './batchDates';
import { cohortSubtitle, facultyNames } from './describe';
import { EnrolmentTable } from './EnrolmentTable';
import { LabRows } from './LabRows';
import { useLabsOfBatches, type BatchLab } from './labsOfBatches';
import { RosterImport } from './RosterImport';
import { TutorPanel } from './TutorPanel';
import { useCanImport } from './useTeachingRole';

const LABS_SHOWN = 6;

function LabGallery({ cohort, labs }: { cohort: CohortSummary; labs: readonly BatchLab[] }) {
  const [now] = useState(() => Date.now());
  const [all, setAll] = useState(false);
  const ordered = byNextDue(labs, now);
  return (
    <div className="flex flex-col items-start gap-6">
      <LabRows
        label={`Labs published to ${cohort.name}`}
        labs={all ? ordered : ordered.slice(0, LABS_SHOWN)}
        lines={(lab) => [`${Date.parse(lab.opensAt) > now ? 'Opens' : 'Opened'} ${moment(lab.opensAt)}`, `Due ${moment(lab.dueAt)}`]}
      />
      {labs.length <= LABS_SHOWN ? null : (
        <Button
          aria-expanded={all}
          onClick={() => {
            setAll(!all);
          }}
        >
          {all ? 'Show fewer' : `Show all ${String(labs.length)} labs`}
        </Button>
      )}
    </div>
  );
}

function BatchLabs({ cohort }: { cohort: CohortSummary }) {
  const { byBatch, available, loading } = useLabsOfBatches();
  if (!available) {
    return null;
  }
  const labs = byBatch.get(cohort.id) ?? [];
  return (
    <Panel title={loading || labs.length === 0 ? 'Labs' : labs.length === 1 ? '1 lab' : `${String(labs.length)} labs`}>
      {loading ? (
        <LoadingState label="Loading the labs" />
      ) : labs.length === 0 ? (
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-sm text-muted">No lab is published to this batch yet.</p>
          <ButtonLink variant="primary" to="/teaching/labs">
            Publish a lab
          </ButtonLink>
        </div>
      ) : (
        <LabGallery cohort={cohort} labs={labs} />
      )}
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
        add={canImport ? <AddStudent cohort={cohort} route="teaching" /> : null}
        {...(canImport
          ? {
              removal: (student) => (
                <RemoveStudent cohort={cohort.id} batch={cohort.name} student={student} route="teaching" />
              ),
            }
          : {})}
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
            subtitle={
              cohort.faculty.length === 0
                ? `${cohortSubtitle(cohort)}. No teacher yet.`
                : `${cohortSubtitle(cohort)}. Taught by ${facultyNames(cohort.faculty)}.`
            }
            actions={<ButtonLink to="/batches">My batches</ButtonLink>}
          />
          <BatchLabs cohort={cohort} />
          <TutorPanel batch={cohort.id} batchName={cohort.name} />
          <ClassList cohort={cohort} enrolments={enrolments} />
          <AiWrittenPanel batch={cohort.id} batchName={cohort.name} />
        </>
      )}
    </QueryStatus>
  );
}
