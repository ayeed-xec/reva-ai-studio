import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState, ErrorState } from '../../ui/states';
import { tierLabels, type TierModels } from './api';

const uses = {
  chat: 'Chat and completions',
  embedding: 'Embeddings',
} as const;

interface TierPanelProps {
  tier: TierModels;
  onRetry: () => void;
}

export function TierPanel({ tier, onRetry }: TierPanelProps) {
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
        columns={[
          { header: 'Model', cell: (model) => <span className="font-mono">{model.id}</span> },
          { header: 'Used for', cell: (model) => uses[model.kind] },
        ]}
      />
    </Panel>
  );
}
