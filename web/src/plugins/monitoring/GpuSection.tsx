import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { Panel } from "../../ui/Panel";
import { EmptyState } from "../../ui/states";
import { gpuBoardQuery, type GpuBoard, type GpuCard } from "./api";
import { celsius, clockTime, gibibytes, percent, reading, watts } from "./format";
import { ProblemNotice } from "./ProblemNotice";

interface PhysicalGpu {
  title: string;
  units: GpuCard[];
}

function physicalGpus(gpus: readonly GpuCard[]): PhysicalGpu[] {
  const grouped = new Map<string, PhysicalGpu>();
  for (const gpu of gpus) {
    const title = `${gpu.node} · GPU ${String(gpu.index)}`;
    const card = grouped.get(title) ?? { title, units: [] };
    card.units.push(gpu);
    grouped.set(title, card);
  }
  return [...grouped.values()];
}

function Readings({ gpu }: { gpu: GpuCard }) {
  return (
    <KpiRow>
      <Kpi label="Memory used" value={reading(gpu.memory_used_bytes, gibibytes)} />
      <Kpi
        label="Utilisation"
        value={reading(gpu.utilisation_percent, percent)}
        progress={
          gpu.utilisation_percent === null
            ? undefined
            : { value: gpu.utilisation_percent, max: 100 }
        }
      />
      <Kpi label="Temperature" value={reading(gpu.temperature_celsius, celsius)} />
      <Kpi label="Power" value={reading(gpu.power_watts, watts)} />
    </KpiRow>
  );
}

function GpuPanel({ gpu }: { gpu: PhysicalGpu }) {
  return (
    <Panel title={gpu.title}>
      <div className="flex flex-col gap-3">
        {gpu.units.map((unit) =>
          unit.mig_instance === null ? (
            <Readings key="whole" gpu={unit} />
          ) : (
            <section
              key={unit.mig_instance}
              aria-label={`MIG ${String(unit.mig_instance)}`}
              className="flex flex-col gap-1.5"
            >
              <h3 className="text-xs font-semibold text-muted">
                MIG slice {unit.mig_instance}
              </h3>
              <Readings gpu={unit} />
            </section>
          ),
        )}
      </div>
    </Panel>
  );
}

function GpuCards({ board }: { board: GpuBoard }) {
  if (board.gpus.length === 0) {
    return (
      <EmptyState
        title="No GPUs are being watched"
        detail="List the cluster's GPUs under [monitoring] gpus in studio.toml, then restart the studio."
      />
    );
  }
  return (
    <div className="flex flex-col gap-3">
      <ProblemNotice problem={board.problem} />
      <p className="text-xs text-muted">Read at {clockTime(board.read_at)}</p>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(420px,1fr))] gap-4">
        {physicalGpus(board.gpus).map((gpu) => (
          <GpuPanel key={gpu.title} gpu={gpu} />
        ))}
      </div>
    </div>
  );
}

export function GpuSection() {
  const board = useQuery(gpuBoardQuery);
  return (
    <QueryStatus
      query={board}
      loading="Reading the GPU metrics"
      failure="The GPU metrics could not be read"
    >
      {(data) => <GpuCards board={data} />}
    </QueryStatus>
  );
}
