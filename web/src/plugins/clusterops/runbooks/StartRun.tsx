import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../../ui/Button';
import { Field, TextArea, TextInput } from '../../../ui/Field';
import { useToasts } from '../../../ui/toasts';
import { Row } from '../Rows';
import { runbooksQuery, startRun, type ClusterRunbook } from '../api';

export function StartRun({ runbook }: { runbook: ClusterRunbook }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [open, setOpen] = useState(false);
  const [subject, setSubject] = useState('');
  const [reason, setReason] = useState('');
  const start = useMutation({
    mutationFn: () => startRun({ runbook: runbook.id, subject: subject.trim(), reason: reason.trim() }),
    onSuccess: async (run) => {
      showToast(`Started "${run.title}" for ${run.subject}. Mark each step done as you go.`, 'ok');
      setSubject('');
      setReason('');
      setOpen(false);
      await queryClient.invalidateQueries({ queryKey: runbooksQuery.queryKey });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    start.mutate();
  }

  return (
    <Row
      title={runbook.title}
      note={runbook.purpose}
      actions={
        <Button
          size="sm"
          aria-expanded={open}
          aria-label={`${open ? 'Close' : 'Open'} ${runbook.title}`}
          onClick={() => {
            setOpen(!open);
          }}
        >
          {open ? 'Close' : 'Open'}
        </Button>
      }
    >
      {open ? (
        <div className="grid gap-x-10 gap-y-6 pt-2 pb-3 lg:grid-cols-2">
          <ol
            aria-label={`Steps of ${runbook.title}`}
            className="flex list-decimal flex-col gap-2 pl-5 text-sm text-text"
          >
            {runbook.steps.map((step) => (
              <li key={step}>{step}</li>
            ))}
          </ol>
          <form aria-label={`Start ${runbook.title}`} onSubmit={submit} className="flex flex-col gap-4">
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
            {start.error === null ? null : (
              <p role="alert" className="text-sm font-medium text-err">
                {start.error.message}
              </p>
            )}
            <div className="flex justify-end">
              <Button type="submit" variant="primary" disabled={start.isPending}>
                Start this runbook
              </Button>
            </div>
          </form>
        </div>
      ) : null}
    </Row>
  );
}
