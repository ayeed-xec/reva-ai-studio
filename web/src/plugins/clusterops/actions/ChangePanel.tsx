import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, TextArea, TextInput } from '../../../ui/Field';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { applyChange, consoleKey, outcomeWords, previewQuery, type ClusterAction, type ClusterPlan } from '../api';
import { ChangeSteps } from './ChangeSteps';

interface ChangePanelProps {
  action: ClusterAction;
  onClose: () => void;
}

export function ChangePanel({ action, onClose }: ChangePanelProps) {
  const plan = useQuery(previewQuery(action));
  return (
    <Panel title="Review the change" actions={<Button onClick={onClose}>Close</Button>}>
      <QueryStatus query={plan} loading="Checking what this change does" failure="This change cannot be made">
        {(reviewed) => <ConfirmChange plan={reviewed} onClose={onClose} />}
      </QueryStatus>
    </Panel>
  );
}

function ConfirmChange({ plan, onClose }: { plan: ClusterPlan; onClose: () => void }) {
  const queryClient = useQueryClient();
  const [reason, setReason] = useState('');
  const [typedName, setTypedName] = useState('');
  const change = useMutation({
    mutationFn: () => applyChange(plan, reason.trim(), typedName.trim()),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: consoleKey });
    },
  });
  const needsName = plan.confirm_by_typing;
  const ready = reason.trim() !== '' && (needsName === null || typedName.trim() === needsName);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    change.mutate();
  }

  if (change.data !== undefined) {
    const outcome = outcomeWords[change.data.outcome];
    return (
      <div className="flex flex-col gap-3">
        <ChangeSteps current={3} />
        <p className="flex flex-wrap items-center gap-2 text-sm text-ink">
          <Pill tone={outcome.tone}>{outcome.label}</Pill>
          {change.data.detail}
        </p>
        <div>
          <Button variant="primary" onClick={onClose}>
            Done
          </Button>
        </div>
      </div>
    );
  }

  return (
    <form aria-label={plan.summary} onSubmit={submit} className="flex flex-col gap-4">
      <ChangeSteps current={reason === '' ? 1 : 2} />
      <div>
        <h3 className="flex flex-wrap items-center gap-2 text-md font-semibold text-ink">
          {plan.summary}
          {plan.risk === 'high' ? <Pill tone="warn">Can interrupt work in progress</Pill> : null}
        </h3>
        <ul className="mt-2 list-disc pl-5 text-sm text-text">
          {plan.impact.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
        {plan.steps.length === 0 ? null : (
          <ol aria-label="Steps this change runs" className="mt-2 list-decimal pl-5 text-sm text-text">
            {plan.steps.map((step) => (
              <li key={step}>{step}</li>
            ))}
          </ol>
        )}
      </div>
      <details className="text-sm">
        <summary className="cursor-pointer text-muted">Show the exact change (advanced)</summary>
        <div className="mt-2 grid gap-2 md:grid-cols-2">
          <Snapshot title="Now" value={plan.before} />
          <Snapshot title="After the change" value={plan.after} />
        </div>
      </details>
      <Field label="Why are you making this change?" hint="Kept in the change history. Up to 500 characters.">
        {(control) => (
          <TextArea
            {...control}
            required
            maxLength={500}
            value={reason}
            onChange={(event) => {
              setReason(event.target.value);
            }}
          />
        )}
      </Field>
      {needsName === null ? null : (
        <Field label={`Type ${needsName} to confirm`} hint="This makes sure the change goes to the right place.">
          {(control) => (
            <TextInput
              {...control}
              autoComplete="off"
              value={typedName}
              onChange={(event) => {
                setTypedName(event.target.value);
              }}
            />
          )}
        </Field>
      )}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted">
          {plan.dry_run_only
            ? 'Practice mode is on: the change is checked and recorded, not sent to the cluster.'
            : 'The change is sent to the cluster as soon as you confirm.'}
        </p>
        <Button type="submit" variant="primary" disabled={!ready || change.isPending}>
          {change.isPending ? 'Making the change' : plan.dry_run_only ? 'Check this change' : plan.summary}
        </Button>
      </div>
      {change.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {change.error.message}
        </p>
      )}
    </form>
  );
}

function Snapshot({ title, value }: { title: string; value: Record<string, unknown> }) {
  return (
    <figure className="flex flex-col gap-1">
      <figcaption className="text-xs font-semibold text-muted">{title}</figcaption>
      <pre className="overflow-x-auto rounded-box border border-line bg-side p-2 font-mono text-xs">
        {JSON.stringify(value, null, 2)}
      </pre>
    </figure>
  );
}
