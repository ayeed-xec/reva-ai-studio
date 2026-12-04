import { keepPreviousData, queryOptions } from "@tanstack/react-query";
import { answerOf, studioApi } from "../../api/client";
import type { components } from "../../api/schema";
import type { Sample } from "../../ui/chartGeometry";

type Schemas = components["schemas"];
export type GpuBoard = Schemas["GpuBoard"];
export type GpuCard = Schemas["GpuCard"];
type SeriesField =
  | "utilisation_percent"
  | "memory_used_bytes"
  | "temperature_celsius"
  | "power_watts";
export type HistoryRange = Schemas["HistoryRange"];
export type UnitSeries = Omit<Schemas["UnitSeries"], SeriesField> & Record<SeriesField, Sample[]>;
export type HistoryBoard = Omit<Schemas["HistoryBoard"], "units"> & { units: UnitSeries[] };

function samples(pairs: readonly (readonly (number | null)[])[]): Sample[] {
  return pairs.map(([at, value]) => [at ?? 0, value ?? null]);
}
export type WorkloadBoard = Schemas["WorkloadBoard"];
export type WorkloadCard = Schemas["WorkloadCard"];
export type ServingBoard = Schemas["ServingBoard"];
export type ServingCard = Schemas["ServingCard"];
export type AlertBoard = Schemas["AlertBoard"];
export type AlertCard = Schemas["AlertCard"];
export type ClusterCapacity = Schemas["ClusterCapacity"];

const refreshEvery = 15 * 1000;

export const gpuBoardQuery = queryOptions({
  queryKey: ["monitoring", "gpus"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/gpus")),
  refetchInterval: refreshEvery,
});

export const historyRanges = ["1h", "6h", "24h", "7d"] as const satisfies readonly HistoryRange[];

export const historyQuery = (range: HistoryRange) =>
  queryOptions({
    queryKey: ["monitoring", "history", range],
    queryFn: async (): Promise<HistoryBoard> => {
      const board = await answerOf(
        studioApi.GET("/api/monitoring/history", { params: { query: { range } } }),
      );
      return {
        ...board,
        units: board.units.map((unit) => ({
          ...unit,
          utilisation_percent: samples(unit.utilisation_percent),
          memory_used_bytes: samples(unit.memory_used_bytes),
          temperature_celsius: samples(unit.temperature_celsius),
          power_watts: samples(unit.power_watts),
        })),
      };
    },
    refetchInterval: 30 * 1000,
    placeholderData: keepPreviousData,
  });

export const workloadBoardQuery = queryOptions({
  queryKey: ["monitoring", "workloads"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/workloads")),
  refetchInterval: refreshEvery,
});

export const servingBoardQuery = queryOptions({
  queryKey: ["monitoring", "serving"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/serving")),
  refetchInterval: refreshEvery,
});

export const alertBoardQuery = queryOptions({
  queryKey: ["monitoring", "alerts"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/alerts")),
  refetchInterval: refreshEvery,
});

export function acknowledgeAlert(id: string): Promise<AlertCard> {
  return answerOf(
    studioApi.POST("/api/monitoring/alerts/{id}/acknowledge", {
      params: { path: { id } },
    }),
  );
}

export const aidaptivCapacityQuery = queryOptions({
  queryKey: ["monitoring", "aidaptiv-capacity"],
  queryFn: () => answerOf(studioApi.GET("/api/clusterops/sessions/capacity")),
  refetchInterval: refreshEvery,
});
