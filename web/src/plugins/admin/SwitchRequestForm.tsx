import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { requestSwitch, routerTiers, switchesQuery, tierLabels, type RouterTier, type TierModels } from './api';

const tierChoices = routerTiers.map((tier) => ({ value: tier, label: `${tierLabels[tier]} tier` }));

type ModelUse = TierModels['models'][number]['kind'];

const useChoices: { value: ModelUse; label: string }[] = [
  { value: 'chat', label: 'Chat and completions' },
  { value: 'embedding', label: 'Embeddings' },
];

const switchToHints: Record<ModelUse, string> = {
  chat: 'The name the router will serve it under, such as student-chat-14b.',
  embedding: 'The name of the embeddings model the router will serve, such as bge-base-en-v1.5.',
};

export function SwitchRequestForm({ tiers }: { tiers: readonly TierModels[] }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [tier, setTier] = useState<RouterTier>('student');
  const [use, setUse] = useState<ModelUse>('chat');
  const [current, setCurrent] = useState('');
  const [requested, setRequested] = useState('');
  const [reason, setReason] = useState('');
  const served = (tiers.find((listed) => listed.tier === tier)?.models ?? []).filter((model) => model.kind === use);
  const currentChoices = [
    { value: '', label: 'Nothing, add a new model' },
    ...served.map((model) => ({ value: model.id, label: model.id })),
  ];
  const request = useMutation({
    mutationFn: () =>
      requestSwitch({
        tier,
        current: current === '' ? null : current,
        requested: requested.trim(),
        reason: reason.trim(),
      }),
    onSuccess: async (recorded) => {
      showToast(
        `Requested ${recorded.requested} on the ${recorded.tier} tier. It waits for the cluster administrator.`,
        'ok',
      );
      setCurrent('');
      setRequested('');
      setReason('');
      await queryClient.invalidateQueries({ queryKey: switchesQuery.queryKey });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    request.mutate();
  }

  return (
    <form aria-label="Request a model switch" onSubmit={submit} className="flex flex-col gap-4">
      <div className="grid gap-4 sm:grid-cols-2 lg:grid-cols-4">
        <Field label="Router tier">
          {(control) => (
            <Select
              {...control}
              options={tierChoices}
              value={tier}
              onChange={(event) => {
                setTier(routerTiers.find((listed) => listed === event.target.value) ?? 'student');
                setCurrent('');
              }}
            />
          )}
        </Field>
        <Field label="Model use">
          {(control) => (
            <Select
              {...control}
              options={useChoices}
              value={use}
              onChange={(event) => {
                setUse(useChoices.find((choice) => choice.value === event.target.value)?.value ?? 'chat');
                setCurrent('');
              }}
            />
          )}
        </Field>
        <Field label="Switch away from">
          {(control) => (
            <Select
              {...control}
              options={currentChoices}
              value={current}
              onChange={(event) => {
                setCurrent(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Switch to" hint={switchToHints[use]}>
          {(control) => (
            <TextInput
              {...control}
              required
              value={requested}
              onChange={(event) => {
                setRequested(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      <Field label="Reason" hint="The cluster administrator reads this. Up to 500 characters.">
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
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted">Nothing changes on the cluster until its administrator makes the switch.</p>
        <Button type="submit" variant="primary" disabled={request.isPending}>
          {request.isPending ? 'Requesting the switch' : 'Request switch'}
        </Button>
      </div>
      {request.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {request.error.message}
        </p>
      )}
    </form>
  );
}
