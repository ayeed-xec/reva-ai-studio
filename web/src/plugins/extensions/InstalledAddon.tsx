import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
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
  onReview: (installation: Installation) => void;
}

export function InstalledAddon({ installation, onReview }: InstalledAddonProps) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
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
      setConfirming(false);
      await refresh();
    },
  });

  const waiting = installation.state === 'waiting_for_approval';

  return (
    <Panel
      title={`${installation.name} ${installation.version}`}
      actions={<Pill tone={stateTones[installation.state]}>{stateLabels[installation.state]}</Pill>}
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-text">
          {waiting ? 'Not checked until it is approved.' : `Health: ${healthLabels[installation.health]}.`}{' '}
          <span className="text-muted">Runs at {installation.base_url}.</span>
        </p>
        <div className="flex flex-wrap gap-2">
          {waiting ? (
            <Button
              variant="primary"
              onClick={() => {
                onReview(installation);
              }}
            >
              Review and approve
            </Button>
          ) : (
            <Button
              disabled={change.isPending}
              onClick={() => {
                change.mutate(installation.state === 'on' ? 'turn-off' : 'turn-on');
              }}
            >
              {installation.state === 'on' ? 'Turn off' : 'Turn on'}
            </Button>
          )}
          {waiting ? null : (
            <Button
              aria-expanded={showCalls}
              onClick={() => {
                setShowCalls(!showCalls);
              }}
            >
              {showCalls ? 'Hide recent calls' : 'Recent calls'}
            </Button>
          )}
          {confirming ? (
            <>
              <Button
                variant="primary"
                disabled={change.isPending}
                onClick={() => {
                  change.mutate('remove');
                }}
              >
                Yes, remove it
              </Button>
              <Button
                onClick={() => {
                  setConfirming(false);
                }}
              >
                Keep it
              </Button>
            </>
          ) : (
            <Button
              onClick={() => {
                setConfirming(true);
              }}
            >
              Remove
            </Button>
          )}
        </div>
        {confirming ? (
          <p className="text-sm text-text">
            Removing {installation.name} stops it at once and deletes its access key, signing secret and everything it
            stored here. This cannot be undone.
          </p>
        ) : null}
        {change.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {change.error.message}
          </p>
        )}
        {showCalls ? <RecentCalls installationId={installation.id} name={installation.name} /> : null}
      </div>
    </Panel>
  );
}
