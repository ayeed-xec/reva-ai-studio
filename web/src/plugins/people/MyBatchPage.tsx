import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { taughtCohortQuery } from './api';
import { cohortSubtitle, facultyNames } from './describe';
import { EnrolmentTable } from './EnrolmentTable';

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
          <EnrolmentTable
            batch={cohort.name}
            enrolments={enrolments}
            emptyDetail="The AI Lab administrators have not imported this batch's class list yet."
          />
        </>
      )}
    </QueryStatus>
  );
}
