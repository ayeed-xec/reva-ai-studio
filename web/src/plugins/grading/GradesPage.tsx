import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { myAssignmentsQuery, type MyAssignment } from './api';
import { LateBadge, StatePill, scoreText, when } from './display';

function Status({ assignment }: { assignment: MyAssignment }) {
  const { latest } = assignment;
  if (latest === null) {
    return <span className="text-muted">Not submitted</span>;
  }
  if (latest.state === 'graded' && assignment.released_at === null) {
    return <span className="text-muted">Submitted, waiting for grades to be released</span>;
  }
  return <StatePill state={latest.state} />;
}

export default function GradesPage() {
  const assignments = useQuery(myAssignmentsQuery);
  return (
    <>
      <PageHead
        title="My grades"
        subtitle="Submit your notebook for each lab here. Your score appears once your instructor releases the grades."
      />
      <QueryStatus query={assignments} loading="Loading your assignments" failure="Your assignments could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="Nothing to submit yet"
              detail="Labs appear here after your faculty publishes one to your class. If you expected one, ask your faculty member."
              action={<ButtonLink to="/labs" variant="primary">Go to my labs</ButtonLink>}
            />
          ) : (
            <Table
              caption="Graded assignments"
              rows={list}
              rowKey={(assignment) => assignment.assignment_id}
              columns={[
                {
                  header: 'Assignment',
                  cell: (assignment) => (
                    <span className="flex items-center gap-2">
                      {assignment.title}
                      <LateBadge late={assignment.latest?.late ?? false} />
                    </span>
                  ),
                },
                {
                  header: 'Due',
                  cell: (assignment) => when(assignment.extension?.due_at ?? assignment.due_at),
                },
                { header: 'Status', cell: (assignment) => <Status assignment={assignment} /> },
                {
                  header: 'Score',
                  numeric: true,
                  cell: (assignment) =>
                    assignment.latest === null
                      ? '—'
                      : assignment.released_at === null
                        ? 'Waiting for instructor'
                        : scoreText(assignment.latest.score),
                },
                {
                  header: 'Action',
                  cell: (assignment) => (
                    <span className="flex flex-wrap gap-2">
                      <ButtonLink
                        variant={assignment.latest === null ? 'primary' : 'secondary'}
                        to={`/grading/assignments/${assignment.assignment_id}`}
                      >
                        {assignment.latest === null ? 'Submit' : 'Open'}
                        <span className="sr-only"> {assignment.title}</span>
                      </ButtonLink>
                      <ButtonLink to={`/notebooks/${assignment.lab_id}`}>
                        Open notebook<span className="sr-only"> for {assignment.title}</span>
                      </ButtonLink>
                    </span>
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
