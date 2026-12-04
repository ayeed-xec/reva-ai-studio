import { Pill, type PillTone } from '../../ui/Pill';
import { stateLabels, type ModelSummary } from './api';

function tone(model: ModelSummary): PillTone {
  if (model.engine?.state === 'running') {
    return 'ok';
  }
  switch (model.state) {
    case 'ready':
      return 'info';
    case 'failed':
      return 'err';
    case 'downloading':
    case 'uploading':
    case 'checking':
      return 'warn';
  }
}

export function ModelStatePill({ model }: { model: ModelSummary }) {
  const label =
    model.engine?.state === 'running'
      ? 'Running for you'
      : model.engine?.state === 'starting'
        ? 'Starting'
        : stateLabels[model.state];
  return <Pill tone={tone(model)}>{label}</Pill>;
}
