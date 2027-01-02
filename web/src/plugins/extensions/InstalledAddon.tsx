import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useId, useState } from 'react';
import { Button } from '../../ui/Button';
import { ConfirmDialog } from '../../ui/Dialog';
import { Pill, type PillTone } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import {
  healthLabels,
  installationsQuery,
  pagesQuery,
  remove,
  stateLabels,
  turnOff,
  turnOn,
  type Installation,
  type InstallationState,
} from './api';
import { RecentCalls } from './RecentCalls';

const stateTones: Record<InstallationState, PillTone> = {
  waiting_for_approval: 'warn',
  on: 'ok',
  off: 'neutral',
};

interface InstalledAddonProps {
  installation: Installation;
  reviewing: boolean;
  onReview: (installation: Installation) => void;
}

export function InstalledAddon({ installation, reviewing, onReview }: InstalledAddonProps) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const titleId = useId();
  const [confirming, setConfirming] = useState(false);
  const [showCalls, setShowCalls] = useState(false);

  async function refresh() {
    await queryClient.invalidateQueries({ queryKey: installationsQuery.queryKey });
    await queryClient.invalidateQueries({ queryKey: pagesQuery.queryKey });
  }

  const change = useMutation({
    mutationFn: (action: 'turn-off' | 'turn-on' | 'remove') => {
      if (action === 'remove') {
        return remove(installation.id);
      }
      return (action === 'turn-off' ? turnOff : turnOn)(installation.id).then(() => undefined);
    },
    onSuccess: async (_, action) => {
      const done = { 'turn-off': 'Turned off', 'turn-on': 'Turned on', remove: 'Removed' }[action];
      showToast(`${done} ${installation.name}.`, 'ok');
      await refresh();
    },
    onSettled: () => {
      setConfirming(false);
    },
  });

  const waiting = installation.state === 'waiting_for_approval';

  return (
    <li>
      <section aria-labelledby={titleId} className="flex flex-col gap-4 px-6 py-5">
        <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
          <div className="flex min-w-0 flex-col gap-1">
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
              <h3 id={titleId} className="text-base font-medium text-ink">
                {`${installation.name} ${installation.version}`}
              </h3>
              <Pill tone={stateTones[installation.state]}>{stateLabels[installation.state]}</Pill>
            </div>
            <p className="text-sm break-words text-muted">
              {waiting ? 'Not checked until it is approved.' : `Health: ${healthLabels[installation.health]}.`}{' '}
              {`Runs at ${installation.base_url}.`}
            </p>
          </div>
          <div className="flex flex-wrap gap-2 sm:ml-auto sm:justify-end">
            {waiting ? (
              <Button
                variant={reviewing ? 'secondary' : 'primary'}
                size="sm"
                onClick={() => {
                  onReview(installation);
                }}
              >
                Review and approve
              </Button>
            ) : (
              <>
                <Button
                  size="sm"
                  aria-expanded={showCalls}
                  onClick={() => {
                    setShowCalls(!showCalls);
                  }}
                >
                  {showCalls ? 'Hide recent calls' : 'Recent calls'}
                </Button>
                <Button
                  size="sm"
                  disabled={change.isPending}
                  onClick={() => {
                    change.mutate(installation.state === 'on' ? 'turn-off' : 'turn-on');
                  }}
                >
                  {installation.state === 'on' ? 'Turn off' : 'Turn on'}
                </Button>
              </>
            )}
            <Button
              size="sm"
              disabled={change.isPending}
              onClick={() => {
                setConfirming(true);
              }}
            >
              Remove
            </Button>
          </div>
        </div>
        {change.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {change.error.message}
          </p>
        )}
        {showCalls ? (
          <div className="-mx-6">
            <RecentCalls installationId={installation.id} name={installation.name} />
          </div>
        ) : null}
      </section>
      {confirming ? (
        <ConfirmDialog
          title={`Remove ${installation.name}?`}
          detail="It stops at once. Its access key, signing secret and everything it stored here are deleted. This cannot be undone."
          confirm="Remove add-on"
          danger
          busy={change.isPending}
          onConfirm={() => {
            change.mutate('remove');
          }}
          onClose={() => {
            setConfirming(false);
          }}
        />
      ) : null}
    </li>
  );
}
