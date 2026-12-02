import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { tierLabels, type ModelSwitch } from './api';
import { formatMoment, personName } from './people';
import { switchSummary } from './WaitingSwitch';

const states: Record<ModelSwitch['state'], { label: string; tone: PillTone }> = {
  requested: { label: 'Waiting', tone: 'warn' },
  completed: { label: 'Completed', tone: 'ok' },
  withdrawn: { label: 'Withdrawn', tone: 'neutral' },
};

function outcome(request: ModelSwitch): string {
  if (request.resolution === null) {
    return 'Waiting for the cluster administrator';
  }
  const { by, at, note } = request.resolution;
  return `${note} (${personName(by)}, ${formatMoment(at)})`;
}

export function SwitchHistory({ switches }: { switches: readonly ModelSwitch[] }) {
  return (
    <Table
      caption="Model switch requests"
      rows={switches}
      rowKey={(request) => request.id}
      columns={[
        { header: 'Requested', cell: (request) => formatMoment(request.requested_at) },
        { header: 'Tier', cell: (request) => tierLabels[request.tier] },
        { header: 'Switch', cell: (request) => <span className="font-mono">{switchSummary(request)}</span> },
        { header: 'Reason', cell: (request) => request.reason },
        { header: 'Requested by', cell: (request) => personName(request.requested_by) },
        {
          header: 'State',
          cell: (request) => <Pill tone={states[request.state].tone}>{states[request.state].label}</Pill>,
        },
        { header: 'Outcome', cell: outcome },
      ]}
    />
  );
}
