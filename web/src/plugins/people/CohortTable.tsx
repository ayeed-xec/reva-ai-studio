import { Link } from 'react-router';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import type { CohortSummary } from './api';
import { facultyNames } from './describe';

interface CohortTableProps {
  caption: string;
  cohorts: readonly CohortSummary[];
  linkTo: (cohort: CohortSummary) => string;
}

export function CohortTable({ caption, cohorts, linkTo }: CohortTableProps) {
  return (
    <Table
      caption={caption}
      rows={cohorts}
      rowKey={(cohort) => cohort.id}
      columns={[
        {
          header: 'Batch',
          cell: (cohort) => (
            <Link to={linkTo(cohort)} className="font-medium text-action hover:text-action-hover">
              {cohort.name}
            </Link>
          ),
        },
        { header: 'Programme', cell: (cohort) => cohort.programme },
        { header: 'Year', cell: (cohort) => cohort.year_of_study, numeric: true },
        { header: 'Students', cell: (cohort) => cohort.enrolled, numeric: true },
        {
          header: 'Faculty',
          cell: (cohort) =>
            cohort.faculty.length === 0 ? <Pill tone="warn">No faculty</Pill> : facultyNames(cohort.faculty),
        },
      ]}
    />
  );
}
