import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { ErrorState } from '../../ui/states';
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

interface ModelRowProps {
  model: Model;
  availability: ModelAvailability | undefined;
}

function ModelRow({ model, availability }: ModelRowProps) {
  const on = availability?.off.has(model.id) !== true;
  return (
    <li className="flex flex-wrap items-center gap-x-6 gap-y-3 py-4">
      <div className="mr-auto flex min-w-0 flex-col gap-0.5">
        <span className="font-mono text-base break-all text-ink">{model.id}</span>
        <span className="text-sm text-muted">{uses[model.kind]}</span>
      </div>
      {availability === undefined ? null : (
        <div className="flex items-center gap-4">
          <Pill tone={on ? 'ok' : 'neutral'}>{on ? 'On' : 'Off'}</Pill>
          <div className="flex w-24 justify-end">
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
          </div>
        </div>
      )}
    </li>
  );
}

export function TierPanel({ tier, availability, onRetry }: TierPanelProps) {
  const title = `${tierLabels[tier.tier]} models`;
  if (tier.problem !== null) {
    return (
      <Panel title={title}>
        <ErrorState title={`The ${tier.tier} router did not answer`} detail={tier.problem} onRetry={onRetry} />
      </Panel>
    );
  }
  return (
    <Panel title={title}>
      {tier.models.length === 0 ? (
        <p className="text-sm text-muted">
          No models are loaded for this tier. Request a switch to ask the cluster administrator to load one.
        </p>
      ) : (
        <ul aria-label={`Models on the ${tier.tier} tier`} className="divide-y divide-line/70">
          {tier.models.map((model) => (
            <ModelRow key={model.id} model={model} availability={availability} />
          ))}
        </ul>
      )}
    </Panel>
  );
}
