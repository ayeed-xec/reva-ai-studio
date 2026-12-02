import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../../ui/Button';
import { Field, TextArea, TextInput } from '../../../ui/Field';
import { Panel } from '../../../ui/Panel';
import { useToasts } from '../../../ui/toasts';
import { runbooksQuery, startRun, type ClusterRunbook } from '../api';

export function StartRun({ runbook }: { runbook: ClusterRunbook }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [subject, setSubject] = useState('');
  const [reason, setReason] = useState('');
  const start = useMutation({
    mutationFn: () => startRun({ runbook: runbook.id, subject: subject.trim(), reason: reason.trim() }),
    onSuccess: async (run) => {
      showToast(`Started "${run.title}" for ${run.subject}. Mark each step done as you go.`, 'ok');
      setSubject('');
      setReason('');
      await queryClient.invalidateQueries({ queryKey: runbooksQuery.queryKey });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    start.mutate();
  }

  return (
    <Panel title={runbook.title}>
      <div className="flex flex-col gap-4">
        <p className="text-sm text-text">{runbook.purpose}</p>
        <ol aria-label={`Steps of ${runbook.title}`} className="list-decimal pl-5 text-sm text-text">
          {runbook.steps.map((step) => (
            <li key={step}>{step}</li>
          ))}
        </ol>
        <form aria-label={`Start ${runbook.title}`} onSubmit={submit} className="grid gap-3 sm:grid-cols-2">
          <Field label={runbook.subject}>
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={100}
                value={subject}
                onChange={(event) => {
                  setSubject(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Why" hint="Up to 500 characters.">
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
          <div className="sm:col-span-2">
            <Button type="submit" variant="primary" disabled={start.isPending}>
              Start this runbook
            </Button>
          </div>
          {start.error === null ? null : (
            <p role="alert" className="text-sm font-medium text-err sm:col-span-2">
              {start.error.message}
            </p>
          )}
        </form>
      </div>
    </Panel>
  );
}
