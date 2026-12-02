import { queryOptions, useQuery } from "@tanstack/react-query";
import { answerOf, studioApi } from "../../api/client";
import type { components } from "../../api/schema";
import { QueryStatus } from "../../shell/QueryStatus";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { EmptyState } from "../../ui/states";

type GpuCard = components["schemas"]["GpuCard"];

const NO_DATA = "No data";
const GIB = 1024 ** 3;

const gpuBoardQuery = queryOptions({
  queryKey: ["monitoring", "gpus"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/gpus")),
  refetchInterval: 15 * 1000,
});

function reading(value: number | null, format: (value: number) => string) {
  return value === null ? NO_DATA : format(value);
}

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
      <Kpi
        label="Memory used"
        value={reading(
          gpu.memory_used_bytes,
          (bytes) => `${(bytes / GIB).toFixed(1)} GiB`,
        )}
      />
      <Kpi
        label="Utilisation"
        value={reading(
          gpu.utilisation_percent,
          (percent) => `${percent.toFixed(0)}%`,
        )}
        progress={
          gpu.utilisation_percent === null
            ? undefined
            : { value: gpu.utilisation_percent, max: 100 }
        }
      />
      <Kpi
        label="Temperature"
        value={reading(
          gpu.temperature_celsius,
          (celsius) => `${celsius.toFixed(0)} °C`,
        )}
      />
      <Kpi
        label="Power"
        value={reading(gpu.power_watts, (watts) => `${watts.toFixed(0)} W`)}
      />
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

export default function MonitoringPage() {
  const board = useQuery(gpuBoardQuery);
  return (
    <>
      <PageHead
        title="GPU monitoring"
        subtitle="Memory, utilisation, temperature and power for each GPU, read from Prometheus every 15 seconds."
      />
      <QueryStatus
        query={board}
        loading="Reading the GPU metrics"
        failure="The GPU metrics could not be read"
      >
        {({ gpus, read_at }) =>
          gpus.length === 0 ? (
            <EmptyState
              title="No GPUs are being watched"
              detail="List the cluster's GPUs under [monitoring] gpus in studio.toml, then restart the studio."
            />
          ) : (
            <div className="flex flex-col gap-4">
              <p className="text-xs text-muted">
                Read at {new Date(read_at).toLocaleTimeString()}
              </p>
              <div className="grid grid-cols-[repeat(auto-fit,minmax(420px,1fr))] gap-4">
                {physicalGpus(gpus).map((gpu) => (
                  <GpuPanel key={gpu.title} gpu={gpu} />
                ))}
              </div>
            </div>
          )
        }
      </QueryStatus>
    </>
  );
}
