import { useRights } from '../../shell/useRights';
import { useQuery } from '@tanstack/react-query';
import { NoBatchState, useHasNoBatch } from '../../shell/NoBatch';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { classNamesQuery, gradingAssignmentsQuery } from './api';
import { submittedText, when } from './display';

export default function ReviewPage() {
  const assignments = useQuery(gradingAssignmentsQuery);
  const rights = useRights();
  const classes = useQuery({ ...classNamesQuery(rights.everywhere('people.manage_cohorts')), enabled: rights.loaded });
  const noBatch = useHasNoBatch();
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Grade work"
        subtitle="Each submission is run again from the top by the grader and scored by the lab's checks. Open one to review it, change a score with a reason, then release the grades."
      />
      <QueryStatus query={assignments} loading="Loading the assignments" failure="The assignments could not be loaded">
        {(list) =>
          list.length === 0 && noBatch ? (
            <NoBatchState />
          ) : list.length === 0 ? (
            <EmptyState
              title="Nothing to grade yet"
              detail="Publish a lab to a class first. Grading starts automatically once students submit."
              action={<ButtonLink to="/teaching/labs" variant="primary">Build and publish labs</ButtonLink>}
            />
          ) : (
            <Table
              caption="Assignments with grading"
              rows={list}
              rowKey={(assignment) => assignment.assignment_id}
              columns={[
                {
                  header: 'Assignment',
                  cell: (assignment) => {
                    const name = classes.data?.get(assignment.batch_id);
                    return name === undefined ? assignment.title : `${assignment.title}, ${name}`;
                  },
                },
                { header: 'Due', cell: (assignment) => when(assignment.due_at) },
                {
                  header: 'Submitted',
                  numeric: true,
                  cell: (assignment) => submittedText(assignment.students, assignment.enrolled),
                },
                { header: 'Waiting to be graded', numeric: true, cell: (assignment) => assignment.waiting },
                {
                  header: 'Grades',
                  cell: (assignment) =>
                    assignment.released_at === null ? (
                      <Pill tone="warn">Grades hidden from students</Pill>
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
    </div>
  );
}
