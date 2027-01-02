import { queryOptions } from "@tanstack/react-query";
import { answerOf, refusal, studioApi } from "../../api/client";
import type { components } from "../../api/schema";
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

type Schemas = components["schemas"];
export type GpuUsageReport = Schemas["GpuUsageReport"];
export type PersonGpuUse = Schemas["PersonGpuUse"];
export type UsageBucket = GpuUsageReport["bucket"];

export interface UsagePeriod {
  from: string;
  to: string;
  bucket: UsageBucket;
}

export const gpuKinds: readonly { key: string; label: string }[] = [
  { key: "gpu", label: "Whole GPU" },
  { key: "mig-2g.48gb", label: "GPU share (48 GB)" },
  { key: "mig-1g.24gb", label: "GPU share (24 GB)" },
  { key: "aidaptiv", label: "aiDAPTIV" },
];

export function dayOffset(days: number, from: Date = new Date()): string {
  return new Date(
    from.getTime() + days * 24 * 60 * 60 * 1000,
  ).toLocaleDateString("en-CA", {
    timeZone: STUDIO_TIME_ZONE,
  });
}

export function termStart(today: string): string {
  const [year, month] = today.split("-").map(Number);
  return `${String(year)}-${(month ?? 1) >= 7 ? "07" : "01"}-01`;
}

export function withoutIdleHours(usage: GpuUsageReport): GpuUsageReport {
  return {
    ...usage,
    series: usage.series.map((point) => (point.people === 0 ? { ...point, gpu_hours: 0 } : point)),
  };
}

export function usageQuery(period: UsagePeriod) {
  return queryOptions({
    queryKey: ["monitoring", "usage", period],
    queryFn: async () =>
      withoutIdleHours(
        await answerOf(
          studioApi.GET("/api/monitoring/usage", { params: { query: period } }),
        ),
      ),
  });
}

export const unattributedQuery = queryOptions({
  queryKey: ["monitoring", "usage", "unattributed"],
  queryFn: () => answerOf(studioApi.GET("/api/monitoring/usage/unattributed")),
});

export async function exportUsage(period: UsagePeriod): Promise<string> {
  const { data, error, response } = await studioApi.GET(
    "/api/monitoring/usage/export",
    {
      params: { query: period },
      parseAs: "text",
    },
  );
  if (!response.ok || data === undefined) {
    throw refusal(response, error);
  }
  return data;
}

export const hours = (value: number) => value.toFixed(1);
