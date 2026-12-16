import { useQuery } from '@tanstack/react-query';
import { formatDateTime } from '../../ui/formatDate';
import { Pill } from '../../ui/Pill';
import { ErrorState, LoadingState } from '../../ui/states';
import { labGradingQuery, type MyAssignment } from './api';

interface LabPanelProps {
  objective: string | null;
  steps: readonly string[];
  assignment: string | null;
}

export function LabPanel({ objective, steps, assignment }: LabPanelProps) {
  return (
    <div className="flex flex-col gap-4 text-sm">
      <section aria-label="Objective" className="flex flex-col gap-1">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted">Objective</h3>
        <p className="text-text">{objective ?? 'Your faculty has not written an objective for this lab.'}</p>
      </section>
      {steps.length === 0 ? null : (
        <section aria-label="Steps" className="flex flex-col gap-1">
          <h3 className="text-xs font-semibold uppercase tracking-wide text-muted">Steps</h3>
          <ol className="m-0 flex list-decimal flex-col gap-1 pl-5 text-text">
            {steps.map((step, index) => (
              <li key={`${String(index)}-${step}`}>{step}</li>
            ))}
          </ol>
        </section>
      )}
      {assignment === null ? (
        <p className="text-muted">This lab is not graded.</p>
      ) : (
        <Grading assignment={assignment} />
      )}
    </div>
  );
}

function Grading({ assignment }: { assignment: string }) {
  const grading = useQuery(labGradingQuery(assignment));
  if (grading.isPending) {
    return <LoadingState label="Loading the due date and your grade" />;
  }
  if (grading.isError) {
    return (
      <ErrorState
        title="The due date and your grade could not be loaded"
        detail="Your notebook still works. Try again in a moment."
        onRetry={() => {
          void grading.refetch();
        }}
      />
    );
  }
  return <GradingFacts page={grading.data} />;
}

export function latestSubmission(page: MyAssignment) {
  return [...page.submissions].sort((one, two) => two.submitted_at.localeCompare(one.submitted_at)).at(0);
}

function GradingFacts({ page }: { page: MyAssignment }) {
  const due = page.extension?.due_at ?? page.assignment.due_at;
  const latest = latestSubmission(page);
  const failing = page.result?.feedback.first_failing_check ?? null;
  const crash = page.result?.feedback.crash ?? null;
  return (
    <>
      <dl className="m-0 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1">
        <dt className="text-muted">Due</dt>
        <dd className="m-0 text-ink">
          {formatDateTime(due)}
          {page.extension === null ? null : ' (your extension)'}
        </dd>
        <dt className="text-muted">Points</dt>
        <dd className="m-0 text-ink">{page.assignment.points_possible}</dd>
      </dl>
      <section aria-label="Latest result" aria-live="polite" className="flex flex-col gap-1">
        <h3 className="text-xs font-semibold uppercase tracking-wide text-muted">Latest result</h3>
        {latest === undefined ? (
          <p className="text-muted">You have not submitted yet. Press Submit my work when you are ready.</p>
        ) : (
          <>
            <p className="flex flex-wrap items-center gap-2 text-text">
              <span>Submitted {formatDateTime(latest.submitted_at)}</span>
              {latest.late ? <Pill tone="warn">Late</Pill> : null}
            </p>
            <p className="text-ink">{resultLine(latest)}</p>
            {failing === null ? null : <p className="text-text">{failing.text}</p>}
            {failing?.hint ? <p className="text-muted">Hint: {failing.hint}</p> : null}
            {crash === null ? null : <p className="text-text">{crash.text}</p>}
          </>
        )}
      </section>
    </>
  );
}

function resultLine(submission: NonNullable<ReturnType<typeof latestSubmission>>): string {
  switch (submission.state) {
    case 'queued':
      return 'Being graded now…';
    case 'graded':
      return submission.score === null
        ? 'Graded. Your score appears when your faculty releases grades.'
        : `${String(submission.score.points)} of ${String(submission.score.points_possible)} points`;
    case 'timed_out':
      return submission.detail ?? 'Grading took too long and was stopped.';
    case 'stopped':
      return submission.detail ?? 'Grading was stopped.';
  }
}
