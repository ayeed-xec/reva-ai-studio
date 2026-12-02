import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { myAssignmentsQuery } from './api';
import { StatePill, scoreText, when } from './display';

export default function GradesPage() {
  const assignments = useQuery(myAssignmentsQuery);
  return (
    <>
      <PageHead
        title="Grades"
        subtitle="Submit each lab notebook for grading. Scores appear here once your instructor releases them."
      />
      <QueryStatus query={assignments} loading="Loading your assignments" failure="Your assignments could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No graded assignments yet"
              detail="Assignments appear here when your instructor sets up grading for a lab."
            />
          ) : (
            <Table
              caption="Graded assignments"
              rows={list}
              rowKey={(assignment) => assignment.assignment_id}
              columns={[
                { header: 'Assignment', cell: (assignment) => assignment.title },
                {
                  header: 'Last submitted',
                  cell: (assignment) =>
                    assignment.latest === null ? 'Not submitted' : when(assignment.latest.submitted_at),
                },
                {
                  header: 'State',
                  cell: (assignment) =>
                    assignment.latest === null ? '—' : <StatePill state={assignment.latest.state} />,
                },
                {
                  header: 'Score',
                  numeric: true,
                  cell: (assignment) =>
                    assignment.released_at === null ? 'Not released' : scoreText(assignment.latest?.score ?? null),
                },
                {
                  header: 'Action',
                  cell: (assignment) => (
                    <ButtonLink to={`/grading/assignments/${assignment.assignment_id}`}>
                      {assignment.latest === null ? 'Submit' : 'Open'}
                      <span className="sr-only"> {assignment.title}</span>
                    </ButtonLink>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
