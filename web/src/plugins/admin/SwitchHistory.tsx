import { Pill, type PillTone } from '../../ui/Pill';
import { tierLabels, type ModelSwitch } from './api';
import { formatMoment, personName } from './people';
import { switchSummary } from './WaitingSwitch';

const states: Record<ModelSwitch['state'], { label: string; tone: PillTone }> = {
  requested: { label: 'Waiting', tone: 'warn' },
  completed: { label: 'Completed', tone: 'ok' },
  withdrawn: { label: 'Withdrawn', tone: 'neutral' },
};

function HistoryRow({ request }: { request: ModelSwitch }) {
  const { label, tone } = states[request.state];
  return (
    <li className="flex flex-col gap-1 py-4 text-sm">
      <div className="flex items-start justify-between gap-4">
        <span className="min-w-0 font-mono text-base break-words text-ink">{switchSummary(request)}</span>
        <Pill tone={tone}>{label}</Pill>
      </div>
      <p className="text-text">{request.reason}</p>
      <p className="text-muted">
        {tierLabels[request.tier]} tier, requested by {personName(request.requested_by)} on{' '}
        {formatMoment(request.requested_at)}
      </p>
      {request.resolution === null ? null : (
        <p className="text-muted">
          {request.resolution.note} ({personName(request.resolution.by)}, {formatMoment(request.resolution.at)})
        </p>
      )}
    </li>
  );
}

export function SwitchHistory({ switches }: { switches: readonly ModelSwitch[] }) {
  return (
    <ul aria-label="Model switch requests" className="divide-y divide-line/70">
      {switches.map((request) => (
        <HistoryRow key={request.id} request={request} />
      ))}
    </ul>
  );
}
