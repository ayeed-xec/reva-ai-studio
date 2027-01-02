import { useQuery } from '@tanstack/react-query';
import { useRef, useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { formatDate } from '../../ui/formatDate';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Ring } from '../../ui/Ring';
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
  type ReviewRow,
} from './api';
import { Dialog } from '../../ui/Dialog';
import { ExtensionDialog } from './ExtensionDialog';
import { submittedText, when } from './display';
import { StudentList } from './StudentList';
import { matchesShow, type Show } from './studentFilter';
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
        {`The ${assignment.students === 1 ? '1 student' : `${String(assignment.students)} students`} in ${who} who submitted will see their score and feedback now. This cannot be undone. You can still change a score afterwards, and the student sees the change at once.`}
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
    return <Pill tone="ok">{`Released ${formatDate(assignment.released_at)}`}</Pill>;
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
                <span className="text-muted">Not signed in yet</span>
              ) : (
                <Button
                  onClick={() => {
                    onExtend({ id, name });
                  }}
                >
                  Give extension <span className="sr-only">to {name}</span>
                </Button>
              ),
          },
        ];
  return (
    <details open={review.submissions.length === 0} className="flex flex-col">
      <summary className="w-fit cursor-pointer rounded-box py-2 text-md font-medium tracking-tight text-ink">
        {`Not submitted yet (${String(review.not_submitted.length)})`}
      </summary>
      <div className="pt-3">
        <Table
          caption="Students who have not submitted"
          rows={review.not_submitted}
          rowKey={(student) => student.email}
          columns={[
            {
              header: 'Student',
              cell: (student) => (
                <span className="flex flex-col gap-0.5">
                  <span className="font-medium text-ink">{student.display_name}</span>
                  <span className="break-all text-muted">{student.email}</span>
                </span>
              ),
            },
            { header: 'Roll number', cell: (student) => student.roll_number },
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
          {
            header: 'Reason',
            cell: (extension) => (
              <span className="flex flex-col gap-0.5">
                <span>{extension.reason}</span>
                <span className="text-muted">Given by {extension.granted_by_name}</span>
              </span>
            ),
          },
        ]}
      />
    </Panel>
  );
}

function Progress({ assignment }: { assignment: GradingAssignment }) {
  const { students, enrolled, waiting, released_at: releasedAt, can_release: canRelease } = assignment;
  return (
    <section aria-label="Progress" className="flex flex-wrap items-center gap-x-8 gap-y-4 rounded-lg bg-side px-6 py-5">
      <div className="flex items-center gap-3">
        <Ring part={enrolled === 0 ? 0 : students / enrolled} size={32} />
        <p className="text-base text-muted">
          <span className="font-medium text-ink">{submittedText(students, enrolled)}</span> submitted
        </p>
      </div>
      {waiting === 0 ? null : (
        <p className="text-base text-muted">
          <span className="font-medium text-ink">{waiting}</span> waiting to be graded
        </p>
      )}
      {releasedAt === null ? (
        <div className="flex flex-col text-sm text-muted md:ml-auto md:text-right">
          <span>Scores are hidden from students until grades are released.</span>
          {canRelease ? null : <span>A teacher of this batch releases the grades.</span>}
        </div>
      ) : null}
    </section>
  );
}

function Review({ review }: { review: GradingReview }) {
  const { assignment, submissions } = review;
  const [chosen, setChosen] = useState<string | undefined>(undefined);
  const [show, setShow] = useState<Show>('all');
  const [search, setSearch] = useState('');
  const [extendee, setExtendee] = useState<Extendee | undefined>(undefined);
  const panel = useRef<HTMLDivElement>(null);
  const rights = useRights();
  const classes = useQuery({ ...classNamesQuery(rights.everywhere('people.manage_cohorts')), enabled: rights.loaded });
  const { can_release: canRelease, can_extend: canExtend } = assignment;
  const canSeeVersions = rights.onBatch('notebooks.view_student_versions', assignment.batch_id);
  const className = classes.data?.get(assignment.batch_id);
  const wanted = search.trim().toLowerCase();
  const shown = submissions.filter(
    (row) => matchesShow(row, show) && row.student_name.toLowerCase().includes(wanted),
  );
  const current = shown.find((row) => row.student_id === chosen) ?? shown[0];
  const place = current === undefined ? -1 : shown.indexOf(current);
  const previous = shown[place - 1];
  const next = current === undefined ? undefined : shown[place + 1];
  const facts = `due ${when(assignment.due_at)}, worth ${String(assignment.points_possible)} points`;

  function select(id: string) {
    setChosen(submissions.find((row) => row.id === id)?.student_id);
    panel.current?.focus();
  }

  function step(to: ReviewRow, last: boolean) {
    setChosen(to.student_id);
    if (last) {
      panel.current?.focus();
    }
  }

  return (
    <>
      <PageHead
        title={assignment.title}
        subtitle={className === undefined ? `D${facts.slice(1)}` : `${className}, ${facts}`}
        actions={
          <>
            <ButtonLink to={gradesCsvUrl(assignment.assignment_id)} reloadDocument download>
              Export marks CSV
            </ButtonLink>
            {canRelease || assignment.released_at !== null ? (
              <ReleaseButton assignment={assignment} className={className} />
            ) : null}
          </>
        }
      />
      <Progress assignment={assignment} />
      {submissions.length === 0 ? (
        <EmptyState title="No submissions yet" detail="Students' notebooks appear here as soon as they submit." />
      ) : (
        <div className="grid items-start gap-6 lg:grid-cols-[18rem_minmax(0,1fr)]">
          <StudentList
            submissions={submissions}
            shown={shown}
            selected={current?.id}
            show={show}
            search={search}
            onShow={setShow}
            onSearch={setSearch}
            onSelect={select}
          />
          <div ref={panel} tabIndex={-1} className="flex min-w-0 scroll-mt-6 flex-col gap-3 outline-none">
            {current === undefined || shown.length < 2 ? null : (
              <nav aria-label="Students" className="flex flex-wrap items-center justify-between gap-3">
                <p aria-live="polite" className="text-sm text-muted tabular-nums">
                  <span className="sr-only">{`${current.student_name}, `}</span>
                  {`${String(place + 1)} of ${String(shown.length)}`}
                </p>
                <div className="flex gap-2">
                  {previous === undefined ? null : (
                    <Button
                      onClick={() => {
                        step(previous, place === 1);
                      }}
                    >
                      Previous <span className="sr-only">student</span>
                    </Button>
                  )}
                  {next === undefined ? null : (
                    <Button
                      onClick={() => {
                        step(next, place === shown.length - 2);
                      }}
                    >
                      Next student
                    </Button>
                  )}
                </div>
              </nav>
            )}
            {current === undefined ? null : (
              <SubmissionReview
                key={current.id}
                row={current}
                actions={
                  <>
                    {canSeeVersions ? (
                      <ButtonLink to={`/notebooks/${assignment.lab_id}/students/${current.student_id}`}>
                        Versions<span className="sr-only">{` of ${current.student_name}'s notebook`}</span>
                      </ButtonLink>
                    ) : null}
                    {canExtend ? (
                      <Button
                        onClick={() => {
                          setExtendee({ id: current.student_id, name: current.student_name });
                        }}
                      >
                        Give extension <span className="sr-only">to {current.student_name}</span>
                      </Button>
                    ) : null}
                  </>
                }
              />
            )}
          </div>
        </div>
      )}
      <NotSubmitted review={review} onExtend={canExtend ? setExtendee : null} />
      <Extensions review={review} />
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
    </>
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
