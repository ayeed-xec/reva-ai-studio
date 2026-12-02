import { queryOptions } from "@tanstack/react-query";
import { answerOf, studioApi } from "../../api/client";
import type { components } from "../../api/schema";

type Schemas = components["schemas"];
export type GpuBoard = Schemas["GpuBoard"];
export type GpuCard = Schemas["GpuCard"];
export type WorkloadBoard = Schemas["WorkloadBoard"];
export type WorkloadCard = Schemas["WorkloadCard"];
export type ServingBoard = Schemas["ServingBoard"];
export type ServingCard = Schemas["ServingCard"];
export type AlertBoard = Schemas["AlertBoard"];
export type AlertCard = Schemas["AlertCard"];

const refreshEvery = 15 * 1000;

export const gpuBoardQuery = queryOptions({
  queryKey: ["monitoring", "gpus"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/gpus")),
  refetchInterval: refreshEvery,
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
