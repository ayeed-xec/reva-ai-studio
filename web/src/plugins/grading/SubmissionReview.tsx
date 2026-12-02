import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { executedNotebookUrl, submissionQuery, useOverrideScore, type GradedSubmission } from './api';
import { ChecksTable, StatePill, pointsText, when } from './display';

function OverrideForm({ submission }: { submission: GradedSubmission }) {
  const [points, setPoints] = useState('');
  const [reason, setReason] = useState('');
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const override = useOverrideScore(submission.id);
  const show = useToasts((state) => state.show);

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (points.trim() === '' || reason.trim() === '') {
      setProblem('Give the new points and the reason; the reason is kept with the audit record and shown to the student.');
      return;
    }
    setProblem(undefined);
    override.mutate(
      { points: Number(points), reason },
      {
        onSuccess: (changed) => {
          show(`${changed.student_name} now has ${pointsText(changed.points, changed.points_possible)}.`, 'ok');
          setPoints('');
          setReason('');
        },
      },
    );
  }

  return (
    <form className="flex flex-col gap-3" onSubmit={handleSubmit}>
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
      <Field label="Reason" error={problem ?? override.error?.message}>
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
      <div>
        <Button type="submit" variant="primary" disabled={override.isPending}>
          {override.isPending ? 'Saving' : 'Change score'}
        </Button>
      </div>
    </form>
  );
}

function Detail({ submission }: { submission: GradedSubmission }) {
  return (
    <div className="flex flex-col gap-3">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        <StatePill state={submission.state} />
        <span className="text-muted">Submitted {when(submission.submitted_at)}</span>
        <span className="font-semibold text-ink">
          Score {pointsText(submission.points, submission.points_possible)}
        </span>
      </p>
      {submission.detail === null ? null : <p className="text-sm text-text">{submission.detail}</p>}
      {submission.checks.length === 0 ? null : <ChecksTable checks={submission.checks} />}
      {submission.adjustments.map((adjustment) => (
        <p key={adjustment.at} className="text-sm text-text">
          {adjustment.reviewer_name} set {adjustment.points} points on {when(adjustment.at)}: {adjustment.reason}
        </p>
      ))}
      {submission.has_executed_notebook ? (
        <div>
          <ButtonLink to={executedNotebookUrl(submission.id, 'reviewer')} reloadDocument download>
            Download the executed notebook
          </ButtonLink>
        </div>
      ) : null}
      {submission.state === 'queued' ? (
        <p className="text-sm text-muted">The score can be changed once grading has finished.</p>
      ) : (
        <OverrideForm submission={submission} />
      )}
    </div>
  );
}

export function SubmissionReview({ submission }: { submission: string }) {
  const detail = useQuery(submissionQuery(submission));
  return (
    <QueryStatus query={detail} loading="Loading the submission" failure="The submission could not be loaded">
      {(loaded) => (
        <Panel title={`${loaded.student_name}'s submission`}>
          <Detail submission={loaded} />
        </Panel>
      )}
    </QueryStatus>
  );
}
