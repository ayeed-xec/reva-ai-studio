import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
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
          <div className="grid gap-4 lg:grid-cols-2">
            <FacultyPanel cohort={cohort} />
            <RosterImport cohort={cohort} route="admin" />
          </div>
          <EnrolmentTable
            batch={cohort.name}
            enrolments={enrolments}
            emptyDetail="Choose the class list (CSV) above to add its students."
          />
        </>
      )}
    </QueryStatus>
  );
}
