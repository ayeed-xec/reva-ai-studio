import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { gradesCsvUrl, reviewQuery, useReleaseGrades, type GradingAssignment } from './api';
import { StatePill, pointsText, when } from './display';
import { SubmissionReview } from './SubmissionReview';

function ReleaseButton({ assignment }: { assignment: GradingAssignment }) {
  const release = useReleaseGrades(assignment.assignment_id);
  const show = useToasts((state) => state.show);
  if (assignment.released_at !== null) {
    return <Button disabled>Released {when(assignment.released_at)}</Button>;
  }
  return (
    <Button
      variant="primary"
      disabled={release.isPending}
      onClick={() => {
        release.mutate(undefined, {
          onSuccess: () => {
            show(`Grades for ${assignment.title} are released to students.`, 'ok');
          },
          onError: (error) => {
            show(error.message, 'err');
          },
        });
      }}
    >
      Release grades
    </Button>
  );
}

export default function ReviewAssignmentPage() {
  const { assignmentId = '' } = useParams();
  const review = useQuery(reviewQuery(assignmentId));
  const [selected, setSelected] = useState<string | undefined>(undefined);
  return (
    <QueryStatus query={review} loading="Loading the submissions" failure="The submissions could not be loaded">
      {({ assignment, submissions }) => (
        <div className="flex flex-col gap-4">
          <PageHead
            title={assignment.title}
            subtitle="Each student's latest submission. Scores stay hidden from students until you release them."
            actions={
              <>
                <ButtonLink to={gradesCsvUrl(assignment.assignment_id)} reloadDocument download>
                  Export marks CSV
                </ButtonLink>
                <ReleaseButton assignment={assignment} />
              </>
            }
          />
          <KpiRow>
            <Kpi label="Students submitted" value={String(assignment.students)} />
            <Kpi label="Waiting to be graded" value={String(assignment.waiting)} />
            <Kpi label="Worth" value={`${String(assignment.points_possible)} points`} />
          </KpiRow>
          {submissions.length === 0 ? (
            <EmptyState title="No submissions yet" detail="Students' notebooks appear here as soon as they submit." />
          ) : (
            <Table
              caption="Latest submission per student"
              rows={submissions}
              rowKey={(row) => row.id}
              columns={[
                { header: 'Student', cell: (row) => row.student_name },
                { header: 'Submitted', cell: (row) => when(row.submitted_at) },
                { header: 'State', cell: (row) => <StatePill state={row.state} /> },
                {
                  header: 'From checks',
                  numeric: true,
                  cell: (row) => pointsText(row.points_from_checks, row.points_possible),
                },
                {
                  header: 'Score',
                  numeric: true,
                  cell: (row) => `${pointsText(row.points, row.points_possible)}${row.adjusted ? ' (changed)' : ''}`,
                },
                {
                  header: 'Action',
                  cell: (row) => (
                    <Button
                      aria-pressed={selected === row.id}
                      onClick={() => {
                        setSelected(row.id);
                      }}
                    >
                      Review<span className="sr-only"> {row.student_name}</span>
                    </Button>
                  ),
                },
              ]}
            />
          )}
          {selected === undefined ? null : <SubmissionReview submission={selected} />}
        </div>
      )}
    </QueryStatus>
  );
}
