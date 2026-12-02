import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { gradingAssignmentsQuery } from './api';
import { limitText } from './display';
import { SetupForm } from './SetupForm';

export default function ReviewPage() {
  const assignments = useQuery(gradingAssignmentsQuery);
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Notebook grading"
        subtitle="Each submission is run again in a clean container and scored by the lab's checks. Review, adjust with a reason, then release."
      />
      <QueryStatus query={assignments} loading="Loading the assignments" failure="The assignments could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No assignment has grading yet"
              detail="Set up grading below with the lab's checks.py; students can submit as soon as it is saved."
            />
          ) : (
            <Table
              caption="Assignments with grading"
              rows={list}
              rowKey={(assignment) => assignment.assignment_id}
              columns={[
                { header: 'Assignment', cell: (assignment) => assignment.title },
                { header: 'Time limit', cell: (assignment) => limitText(assignment.time_limit_seconds) },
                { header: 'Students submitted', numeric: true, cell: (assignment) => assignment.students },
                { header: 'Waiting to be graded', numeric: true, cell: (assignment) => assignment.waiting },
                {
                  header: 'Grades',
                  cell: (assignment) =>
                    assignment.released_at === null ? (
                      <Pill tone="warn">Not released</Pill>
                    ) : (
                      <Pill tone="ok">Released</Pill>
                    ),
                },
                {
                  header: 'Action',
                  cell: (assignment) => (
                    <ButtonLink to={`/grading/review/${assignment.assignment_id}`}>
                      Review<span className="sr-only"> {assignment.title}</span>
                    </ButtonLink>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
      <Panel title="Set up grading for an assignment">
        <SetupForm />
      </Panel>
    </div>
  );
}
