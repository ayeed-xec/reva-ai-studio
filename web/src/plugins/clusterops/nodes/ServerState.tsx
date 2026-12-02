import { Pill } from '../../../ui/Pill';
import type { ClusterServer } from '../api';

export function ServerState({ server }: { server: ClusterServer }) {
  if (!server.ready) {
    return <Pill tone="err">Not answering</Pill>;
  }
  return server.takes_new_work ? <Pill tone="ok">Taking new work</Pill> : <Pill tone="warn">Paused</Pill>;
}

export function GpuUseList({ server }: { server: ClusterServer }) {
  if (server.gpus.length === 0) {
    return <>No GPUs</>;
  }
  return (
    <ul className="flex flex-col gap-0.5">
      {server.gpus.map((gpu) => (
        <li key={gpu.resource}>{`${gpu.label}: ${String(gpu.in_use)} of ${String(gpu.total)}`}</li>
      ))}
    </ul>
  );
}
