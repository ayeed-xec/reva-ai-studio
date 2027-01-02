import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextArea } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { resolveSwitch, switchesQuery, tierLabels, type ModelSwitch, type SwitchOutcome } from './api';
import { formatMoment, personName } from './people';

export function switchSummary(request: ModelSwitch): string {
  return request.current === null ? `Add ${request.requested}` : `${request.current} to ${request.requested}`;
}

export function WaitingSwitch({ request }: { request: ModelSwitch }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [note, setNote] = useState('');
  const resolve = useMutation({
    mutationFn: (outcome: SwitchOutcome) => resolveSwitch(request.id, outcome, note.trim()),
    onSuccess: async (resolved) => {
      showToast(
        resolved.state === 'completed'
          ? `Recorded the switch to ${resolved.requested} as completed.`
          : `Withdrew the switch to ${resolved.requested}.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: switchesQuery.queryKey });
    },
  });
  const blank = note.trim() === '';

  return (
    <Panel title={`Waiting on the ${tierLabels[request.tier].toLowerCase()} tier`}>
      <div className="flex flex-col gap-5">
        <div className="flex flex-col gap-1">
          <p className="font-mono text-base break-words text-ink">{switchSummary(request)}</p>
          <p className="text-sm text-text">{request.reason}</p>
          <p className="text-sm text-muted">
            Requested by {personName(request.requested_by)} on {formatMoment(request.requested_at)}
          </p>
        </div>
        <Field
          label="Note for the record"
          hint="Say what the cluster administrator did, or why the switch is no longer needed."
        >
          {(control) => (
            <TextArea
              {...control}
              maxLength={500}
              value={note}
              onChange={(event) => {
                setNote(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex flex-wrap justify-end gap-2">
          <Button
            disabled={blank || resolve.isPending}
            onClick={() => {
              resolve.mutate('withdrawn');
            }}
          >
            Withdraw
          </Button>
          <Button
            variant="primary"
            disabled={blank || resolve.isPending}
            onClick={() => {
              resolve.mutate('completed');
            }}
          >
            Mark completed
          </Button>
        </div>
        {resolve.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {resolve.error.message}
          </p>
        )}
      </div>
    </Panel>
  );
}
