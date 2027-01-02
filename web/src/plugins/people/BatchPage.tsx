import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { AddStudent } from './AddStudent';
import { RemoveStudent } from './RemoveStudent';
import { cohortQuery } from './api';
import { cohortSubtitle } from './describe';
import { EnrolmentTable } from './EnrolmentTable';
import { FacultyPanel } from './FacultyPanel';
import { RosterImport } from './RosterImport';

export default function BatchPage() {
  const { cohortId = '' } = useParams();
  const roster = useQuery(cohortQuery(cohortId));
  return (
    <QueryStatus query={roster} loading="Loading the batch" failure="The batch could not be loaded">
      {({ cohort, enrolments }) => (
        <>
          <PageHead
            title={cohort.name}
            subtitle={cohortSubtitle(cohort)}
            actions={<ButtonLink to="/admin/batches">All batches</ButtonLink>}
          />
          <FacultyPanel cohort={cohort} />
          <RosterImport cohort={cohort} route="admin" />
          <EnrolmentTable
            batch={cohort.name}
            enrolments={enrolments}
            add={<AddStudent cohort={cohort} route="admin" />}
            removal={(student) => (
              <RemoveStudent cohort={cohort.id} batch={cohort.name} student={student} route="admin" />
            )}
            emptyDetail="Choose the class list (CSV) above to add its students."
          />
        </>
      )}
    </QueryStatus>
  );
}
