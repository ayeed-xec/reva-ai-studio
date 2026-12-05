import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import type { Column } from '../../ui/Table';
import { Table } from '../../ui/Table';
import { EmptyState, ErrorState } from '../../ui/states';
import { tierLabels, type TierModels } from './api';

const uses = {
  chat: 'Chat and completions',
  embedding: 'Embeddings',
} as const;

type Model = TierModels['models'][number];

export interface ModelAvailability {
  off: ReadonlySet<string>;
  busy: boolean;
  onSwitch: (model: string, on: boolean) => void;
}

interface TierPanelProps {
  tier: TierModels;
  availability: ModelAvailability | undefined;
  onRetry: () => void;
}

function columns(availability: ModelAvailability | undefined): Column<Model>[] {
  const always: Column<Model>[] = [
    { header: 'Model', cell: (model) => <span className="font-mono">{model.id}</span> },
    { header: 'Used for', cell: (model) => uses[model.kind] },
  ];
  if (availability === undefined) {
    return always;
  }
  return [
    ...always,
    {
      header: 'Through the gateway',
      cell: (model) => {
        const on = !availability.off.has(model.id);
        return (
          <span className="flex items-center gap-3">
            <span>{on ? 'On' : 'Off'}</span>
            {on ? (
              <ConfirmButton
                aria-label={`Turn off ${model.id}`}
                disabled={availability.busy}
                title={`Turn off ${model.id}?`}
                detail="Nobody can use it through the gateway until you turn it back on: chats, the playground, labs and access keys that ask for it are refused."
                confirm="Turn off"
                onConfirm={() => {
                  availability.onSwitch(model.id, false);
                }}
              >
                Turn off
              </ConfirmButton>
            ) : (
              <Button
                aria-label={`Turn on ${model.id}`}
                disabled={availability.busy}
                onClick={() => {
                  availability.onSwitch(model.id, true);
                }}
              >
                Turn on
              </Button>
            )}
          </span>
        );
      },
    },
  ];
}

export function TierPanel({ tier, availability, onRetry }: TierPanelProps) {
  const label = tierLabels[tier.tier];
  if (tier.problem !== null) {
    return (
      <Panel title={`${label} tier`}>
        <ErrorState title={`The ${tier.tier} router did not answer`} detail={tier.problem} onRetry={onRetry} />
      </Panel>
    );
  }
  if (tier.models.length === 0) {
    return (
      <Panel title={`${label} tier`}>
        <EmptyState
          title={`The ${tier.tier} router serves no models`}
          detail="Request a switch below to ask the cluster administrator to load one."
        />
      </Panel>
    );
  }
  return (
    <Panel title={`${label} tier`} flush>
      <Table
        caption={`Models on the ${tier.tier} tier`}
        rows={tier.models}
        rowKey={(model) => model.id}
        columns={columns(availability)}
      />
    </Panel>
  );
}
