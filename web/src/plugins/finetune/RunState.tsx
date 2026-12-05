import type { PillTone } from '../../ui/Pill';
import { Pill } from '../../ui/Pill';
import type { RunState, Template } from './api';
import { formatDateTime } from '../../ui/formatDate';

export const stateLabels: Record<RunState, string> = {
  waiting: 'Waiting',
  starting: 'Starting',
  running: 'Running',
  succeeded: 'Succeeded',
  failed: 'Failed',
  stopped: 'Stopped',
};

const stateTones: Record<RunState, PillTone> = {
  waiting: 'neutral',
  starting: 'info',
  running: 'ok',
  succeeded: 'ok',
  failed: 'err',
  stopped: 'warn',
};

export const templateLabels: Record<Template, string> = {
  lora: 'LoRA',
  qlora: 'QLoRA',
  full: 'Full fine-tune',
};

export function RunStatePill({ state }: { state: RunState }) {
  return <Pill tone={stateTones[state]}>{stateLabels[state]}</Pill>;
}

export function ClusterNotice() {
  return (
    <p role="status" className="rounded-box border border-line bg-warn-bg px-3 py-2 text-sm text-warn">
      The cluster did not answer, so the states shown are the last ones recorded. They update once the cluster answers
      again.
    </p>
  );
}

export function when(timestamp: string) {
  return formatDateTime(timestamp);
}
