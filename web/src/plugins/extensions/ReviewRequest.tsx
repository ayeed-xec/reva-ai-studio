import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { approve, installationsQuery, pagesQuery, type Approval, type Installation } from './api';

interface ReviewRequestProps {
  installation: Installation;
  onApproved: (approval: Approval) => void;
}

function eventLabel(event: string) {
  return event.replace('.', ': ').replaceAll('_', ' ');
}

export function ReviewRequest({ installation, onApproved }: ReviewRequestProps) {
  const queryClient = useQueryClient();
  const [chosen, setChosen] = useState<ReadonlySet<string>>(
    () => new Set(installation.requested_permissions.map((permission) => permission.name)),
  );
  const approval = useMutation({
    mutationFn: () =>
      approve(
        installation.id,
        installation.requested_permissions.map((permission) => permission.name).filter((name) => chosen.has(name)),
      ),
    onSuccess: async (approved) => {
      onApproved(approved);
      await queryClient.invalidateQueries({ queryKey: installationsQuery.queryKey });
      await queryClient.invalidateQueries({ queryKey: pagesQuery.queryKey });
    },
  });

  function toggle(name: string) {
    const next = new Set(chosen);
    if (next.has(name)) {
      next.delete(name);
    } else {
      next.add(name);
    }
    setChosen(next);
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    approval.mutate();
  }

  return (
    <form aria-label={`Review ${installation.name}`} onSubmit={submit} className="flex flex-col gap-4">
      <p className="text-sm text-text">
        {installation.name} {installation.version} runs at {installation.base_url}. Untick anything you do not want it to
        do; the rest is allowed once you approve.
      </p>
      {installation.requested_permissions.length === 0 ? (
        <p className="text-sm text-muted">It asks for nothing beyond showing its own pages.</p>
      ) : (
        <fieldset className="flex flex-col gap-2">
          <legend className="mb-1 text-xs font-semibold text-ink">What it asks to do</legend>
          {installation.requested_permissions.map((permission) => (
            <label key={permission.name} className="flex items-start gap-2 text-sm text-text">
              <input
                type="checkbox"
                className="mt-0.5 size-4 accent-action"
                checked={chosen.has(permission.name)}
                onChange={() => {
                  toggle(permission.name);
                }}
              />
              {permission.description}
            </label>
          ))}
        </fieldset>
      )}
      <dl className="grid gap-2 text-sm sm:grid-cols-2">
        <div>
          <dt className="text-xs font-semibold text-ink">Pages it adds</dt>
          <dd className="text-muted">
            {installation.pages.length === 0 ? 'None' : installation.pages.map((page) => page.label).join(', ')}
          </dd>
        </div>
        <div>
          <dt className="text-xs font-semibold text-ink">What it reacts to</dt>
          <dd className="text-muted">
            {installation.events.length === 0 && installation.schedules.length === 0
              ? 'Nothing'
              : [
                  ...installation.events.map(eventLabel),
                  ...installation.schedules.map((schedule) => `${schedule.name} on a timetable`),
                ].join(', ')}
          </dd>
        </div>
      </dl>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted">Nothing runs until you approve.</p>
        <Button type="submit" variant="primary" disabled={approval.isPending}>
          {approval.isPending ? 'Approving' : 'Approve and turn on'}
        </Button>
      </div>
      {approval.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {approval.error.message}
        </p>
      )}
    </form>
  );
}
