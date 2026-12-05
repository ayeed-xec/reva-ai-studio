import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import {
  classNamesQuery,
  gradesCsvUrl,
  reviewQuery,
  useReleaseGrades,
  type GradingAssignment,
  type GradingReview,
} from './api';
import { Dialog } from '../../ui/Dialog';
import { ExtensionDialog } from './ExtensionDialog';
import { LateBadge, StatePill, pointsText, submittedText, when } from './display';
import { SubmissionReview } from './SubmissionReview';

function ReleaseDialog({
  assignment,
  className,
  onClose,
}: {
  assignment: GradingAssignment;
  className: string | undefined;
  onClose: () => void;
}) {
  const release = useReleaseGrades(assignment.assignment_id);
  const show = useToasts((state) => state.show);
  const who = className ?? 'the class';
  return (
    <Dialog title={`Release grades for ${assignment.title}?`} onClose={onClose}>
      <p className="text-sm text-text">
        {`The ${String(assignment.students)} students in ${who} who submitted will see their score and feedback now. This cannot be undone.`}
      </p>
      {assignment.waiting === 0 ? null : (
        <p className="text-sm font-medium text-warn">{`${String(assignment.waiting)} still waiting to be graded.`}</p>
      )}
      {release.error === null ? null : <p className="text-xs font-medium text-err">{release.error.message}</p>}
      <div className="flex justify-end gap-2">
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="primary"
          disabled={release.isPending}
          onClick={() => {
            release.mutate(undefined, {
              onSuccess: () => {
                show(`Grades for ${assignment.title} are released to students.`, 'ok');
                onClose();
              },
            });
          }}
        >
          {release.isPending ? 'Releasing' : 'Release grades now'}
        </Button>
      </div>
    </Dialog>
  );
}

function ReleaseButton({ assignment, className }: { assignment: GradingAssignment; className: string | undefined }) {
  const [asking, setAsking] = useState(false);
  if (assignment.released_at !== null) {
    return <Button disabled>Released {when(assignment.released_at)}</Button>;
  }
  return (
    <>
      <Button
        variant="primary"
        title="Students cannot see scores until you release them."
        onClick={() => {
          setAsking(true);
        }}
      >
        Release grades
      </Button>
      {asking ? (
        <ReleaseDialog
          assignment={assignment}
          className={className}
          onClose={() => {
            setAsking(false);
          }}
        />
      ) : null}
    </>
  );
}

interface Extendee {
  id: string;
  name: string;
}

function NotSubmitted({ review, onExtend }: { review: GradingReview; onExtend: ((student: Extendee) => void) | null }) {
  if (review.not_submitted.length === 0) {
    return null;
  }
  const extend =
    onExtend === null
      ? []
      : [
          {
            header: 'Action',
            cell: ({ student_id: id, display_name: name }: GradingReview['not_submitted'][number]) =>
              id === null ? (
                <span className="text-xs text-muted">Not signed in yet</span>
              ) : (
                <Button
                  onClick={() => {
                    onExtend({ id, name });
                  }}
                >
                  Give extension<span className="sr-only"> to {name}</span>
                </Button>
              ),
          },
        ];
  return (
    <details className="rounded-box border border-line bg-bg">
      <summary className="cursor-pointer px-3.5 py-3 text-base font-semibold text-ink">
        {`Not submitted yet (${String(review.not_submitted.length)})`}
      </summary>
      <div className="border-t border-line p-2">
        <Table
          caption="Students who have not submitted"
          rows={review.not_submitted}
          rowKey={(student) => student.email}
          columns={[
            { header: 'Roll number', cell: (student) => student.roll_number },
            { header: 'Name', cell: (student) => student.display_name },
            { header: 'Email', cell: (student) => student.email },
            ...extend,
          ]}
        />
      </div>
    </details>
  );
}

function Extensions({ review }: { review: GradingReview }) {
  if (review.extensions.length === 0) {
    return null;
  }
  return (
    <Panel title="Extensions given" flush>
      <Table
        caption="Extensions given"
        rows={review.extensions}
        rowKey={(extension) => extension.student_id}
        columns={[
          { header: 'Student', cell: (extension) => extension.student_name },
          { header: 'Can submit until', cell: (extension) => when(extension.due_at) },
          { header: 'Reason', cell: (extension) => extension.reason },
          { header: 'Given by', cell: (extension) => extension.granted_by_name },
        ]}
      />
    </Panel>
  );
}

function Review({ review }: { review: GradingReview }) {
  const { assignment, submissions } = review;
  const [selected, setSelected] = useState<string | undefined>(undefined);
  const [extendee, setExtendee] = useState<Extendee | undefined>(undefined);
  const panel = useRef<HTMLDivElement>(null);
  const rights = useRights();
  const classes = useQuery({ ...classNamesQuery(rights.everywhere('people.manage_cohorts')), enabled: rights.loaded });
  const { can_release: canRelease, can_extend: canExtend } = assignment;
  const canSeeVersions = useRights().onBatch('notebooks.view_student_versions', assignment.batch_id);
  const className = classes.data?.get(assignment.batch_id);
  const position = submissions.findIndex((row) => row.id === selected);
  const next = submissions.at(position + 1);

  useEffect(() => {
    if (selected !== undefined) {
      panel.current?.focus();
    }
  }, [selected]);

  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title={className === undefined ? assignment.title : `${assignment.title}, ${className}`}
        subtitle="Each student's latest submission. Scores stay hidden from students until grades are released."
        actions={
          <>
            <ButtonLink to={gradesCsvUrl(assignment.assignment_id)} reloadDocument download>
              Export marks CSV
            </ButtonLink>
            {canRelease ? <ReleaseButton assignment={assignment} className={className} /> : null}
          </>
        }
      />
      <ol className="flex list-decimal flex-col gap-0.5 pl-5 text-sm text-text">
        <li>Open each submission and read the feedback.</li>
        <li>Change a score if it needs it, and give a reason.</li>
        <li>{canRelease ? 'Release grades when you are ready.' : 'A teacher of this batch releases the grades.'}</li>
      </ol>
      <KpiRow>
        <Kpi
          label="Submitted"
          value={submittedText(assignment.students, assignment.enrolled)}
          detail={`Due ${when(assignment.due_at)}`}
        />
        <Kpi label="Waiting to be graded" value={String(assignment.waiting)} />
        <Kpi label="Worth" value={`${String(assignment.points_possible)} points`} />
      </KpiRow>
      {submissions.length === 0 ? (
        <EmptyState
          title="No submissions yet"
          detail="Students' notebooks appear here as soon as they submit. Check the list of students who have not submitted below."
        />
      ) : (
        <Table
          caption="Latest submission per student"
          rows={submissions}
          rowKey={(row) => row.id}
          columns={[
            {
              header: 'Student',
              cell: (row) => (
                <span className="flex items-center gap-2">
                  {row.student_name}
                  <LateBadge late={row.late} />
                </span>
              ),
            },
            { header: 'Submitted', cell: (row) => when(row.submitted_at) },
            { header: 'State', cell: (row) => <StatePill state={row.state} /> },
            {
              header: 'Auto score',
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
                <span className="flex gap-2">
                  <Button
                    aria-pressed={selected === row.id}
                    onClick={() => {
                      setSelected(row.id);
                    }}
                  >
                    Review<span className="sr-only"> {row.student_name}</span>
                  </Button>
                  {canSeeVersions ? (
                    <ButtonLink to={`/notebooks/${assignment.lab_id}/students/${row.student_id}`}>
                      Versions<span className="sr-only">{` of ${row.student_name}'s notebook`}</span>
                    </ButtonLink>
                  ) : null}
                  {canExtend ? (
                    <Button
                      onClick={() => {
                        setExtendee({ id: row.student_id, name: row.student_name });
                      }}
                    >
                      Give extension<span className="sr-only"> to {row.student_name}</span>
                    </Button>
                  ) : null}
                </span>
              ),
            },
          ]}
        />
      )}
      <NotSubmitted review={review} onExtend={canExtend ? setExtendee : null} />
      <Extensions review={review} />
      <div ref={panel} tabIndex={-1} className="outline-none">
        {selected === undefined ? null : (
          <SubmissionReview
            key={selected}
            submission={selected}
            onNext={next === undefined ? undefined : () => { setSelected(next.id); }}
          />
        )}
      </div>
      {extendee === undefined ? null : (
        <ExtensionDialog
          assignment={assignment.assignment_id}
          student={extendee.id}
          studentName={extendee.name}
          currentDue={assignment.due_at}
          onClose={() => {
            setExtendee(undefined);
          }}
        />
      )}
    </div>
  );
}

export default function ReviewAssignmentPage() {
  const { assignmentId = '' } = useParams();
  const review = useQuery(reviewQuery(assignmentId));
  return (
    <QueryStatus query={review} loading="Loading the submissions" failure="The submissions could not be loaded">
      {(loaded) => <Review review={loaded} />}
    </QueryStatus>
  );
}
