import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent, type ReactNode } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { executedNotebookUrl, submissionQuery, useOverrideScore, type GradedSubmission, type ReviewRow } from './api';
import { ChecksTable, Feedback, LateBadge, StatePill, pointsText, when } from './display';
import { useUnsaved } from '../../shell/unsaved';

function OverrideForm({ submission }: { submission: GradedSubmission }) {
  const [points, setPoints] = useState(submission.points === null ? '' : String(submission.points));
  const [reason, setReason] = useState('');
  useUnsaved(reason.trim() !== '');
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const override = useOverrideScore(submission.id);
  const show = useToasts((state) => state.show);

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (points.trim() === '' || reason.trim() === '') {
      setProblem('Give the new points and a short reason.');
      return;
    }
    setProblem(undefined);
    override.mutate(
      { points: Number(points), reason },
      {
        onSuccess: (changed) => {
          show(`${changed.student_name} now has ${pointsText(changed.points, changed.points_possible)}.`, 'ok');
          setReason('');
        },
      },
    );
  }

  return (
    <form className="flex flex-col gap-4" onSubmit={handleSubmit}>
      <div className="grid items-start gap-4 sm:grid-cols-[11rem_minmax(0,1fr)]">
        <Field label={`New points, out of ${String(submission.points_possible ?? 0)}`}>
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={0}
              max={submission.points_possible ?? undefined}
              value={points}
              onChange={(event) => {
                setPoints(event.currentTarget.value);
              }}
            />
          )}
        </Field>
        <Field label="Reason (the student will see this)" error={problem ?? override.error?.message}>
          {(control) => (
            <TextArea
              {...control}
              value={reason}
              onChange={(event) => {
                setReason(event.currentTarget.value);
              }}
            />
          )}
        </Field>
      </div>
      <div className="flex justify-end">
        <Button type="submit" disabled={override.isPending}>
          {override.isPending ? 'Saving' : 'Change score'}
        </Button>
      </div>
    </form>
  );
}

function Score({ submission }: { submission: GradedSubmission }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-4">
      <div className="flex flex-col gap-1">
        <p className="text-2xl font-medium tracking-[-0.035em] text-ink tabular-nums">
          <span className="sr-only">Score </span>
          {pointsText(submission.points, submission.points_possible)}
        </p>
        {submission.adjusted ? (
          <p className="text-sm text-muted">
            {`Changed by a reviewer. Auto score ${pointsText(submission.points_from_checks, submission.points_possible)}`}
          </p>
        ) : null}
      </div>
      {submission.has_executed_notebook ? (
        <ButtonLink to={executedNotebookUrl(submission.id, 'reviewer')} reloadDocument download>
          Download graded notebook
        </ButtonLink>
      ) : null}
    </div>
  );
}

function Detail({ submission }: { submission: GradedSubmission }) {
  return (
    <div className="flex flex-col gap-6">
      <Score submission={submission} />
      {submission.detail === null ? null : <p className="text-sm text-text">{submission.detail}</p>}
      <Feedback feedback={submission.feedback} />
      {submission.checks.length === 0 ? null : (
        <div className="-mx-6">
          <ChecksTable checks={submission.checks} />
        </div>
      )}
      {submission.adjustments.map((adjustment) => (
        <p key={adjustment.at} className="text-sm text-text">
          {adjustment.reviewer_name} set {adjustment.points} points on {when(adjustment.at)}: {adjustment.reason}
        </p>
      ))}
      {submission.state === 'queued' ? (
        <p className="text-sm text-muted">The score can be changed once grading has finished.</p>
      ) : (
        <OverrideForm submission={submission} />
      )}
    </div>
  );
}

interface SubmissionReviewProps {
  row: ReviewRow;
  actions: ReactNode;
}

export function SubmissionReview({ row, actions }: SubmissionReviewProps) {
  const detail = useQuery(submissionQuery(row.id));
  return (
    <Panel title={row.student_name} description={`Submitted ${when(row.submitted_at)}`} actions={actions}>
      <div className="flex flex-col gap-6 pt-2">
        <p className="flex flex-wrap gap-2">
          <StatePill state={row.state} />
          <LateBadge late={row.late} />
        </p>
        <QueryStatus query={detail} loading="Loading the submission" failure="The submission could not be loaded">
          {(loaded) => <Detail submission={loaded} />}
        </QueryStatus>
      </div>
    </Panel>
  );
}
