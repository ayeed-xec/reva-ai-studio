import { queryOptions } from "@tanstack/react-query";
import { answerOf, completed, studioApi } from "../../api/client";
import type { components } from "../../api/schema";

type Schemas = components["schemas"];
export type InsightsFilters = Schemas["InsightsFilters"];
export type InsightsOverview = Schemas["InsightsOverview"];
export type InsightsTopUsers = Schemas["InsightsTopUsers"];
export type InsightsTopUser = Schemas["InsightsTopUser"];
export type InsightsPerson = Schemas["InsightsPerson"];
export type InsightsStudents = Schemas["InsightsStudents"];
export type InsightsFaculty = Schemas["InsightsFaculty"];
export type InsightsResearchers = Schemas["InsightsResearchers"];
export type InsightsModel = Schemas["InsightsModel"];
export type InsightsAi = Schemas["InsightsAi"];
export type InsightsSummaries = Schemas["InsightsSummaries"];
export type InsightsSummaryMail = Schemas["InsightsSummaryMail"];
export type Ranking = InsightsTopUsers["by"];
export type InsightsRole = NonNullable<Scope["role"]>;

export interface Scope {
  from: string;
  to: string;
  role?: "student" | "faculty" | "researcher" | "admin" | "management";
  cohort?: string;
  department?: string;
  model?: string;
}

export const filtersQuery = queryOptions({
  queryKey: ["insights", "filters"],
  queryFn: () => answerOf(studioApi.GET("/api/insights/filters")),
});

export function overviewQuery(scope: Scope) {
  return queryOptions({
    queryKey: ["insights", "overview", scope],
    queryFn: () =>
      answerOf(
        studioApi.GET("/api/insights/overview", { params: { query: scope } }),
      ),
  });
}

export function topUsersQuery(scope: Scope, by: Ranking) {
  return queryOptions({
    queryKey: ["insights", "top-users", scope, by],
    queryFn: () =>
      answerOf(
        studioApi.GET("/api/insights/top-users", {
          params: { query: { ...scope, by } },
        }),
      ),
  });
}

export function studentsQuery(scope: Scope) {
  return queryOptions({
    queryKey: ["insights", "students", scope],
    queryFn: () =>
      answerOf(
        studioApi.GET("/api/insights/students", { params: { query: scope } }),
      ),
  });
}

export function facultyQuery(scope: Scope) {
  return queryOptions({
    queryKey: ["insights", "faculty", scope],
    queryFn: () =>
      answerOf(
        studioApi.GET("/api/insights/faculty", { params: { query: scope } }),
      ),
  });
}

export function researchersQuery(scope: Scope) {
  return queryOptions({
    queryKey: ["insights", "researchers", scope],
    queryFn: () =>
      answerOf(
        studioApi.GET("/api/insights/researchers", {
          params: { query: scope },
        }),
      ),
  });
}

export function aiQuery(scope: Scope) {
  return queryOptions({
    queryKey: ["insights", "ai", scope],
    queryFn: () =>
      answerOf(studioApi.GET("/api/insights/ai", { params: { query: scope } })),
  });
}

export const summariesQuery = queryOptions({
  queryKey: ["insights", "summaries"],
  queryFn: () => answerOf(studioApi.GET("/api/insights/summaries")),
});

export const summaryMailQuery = queryOptions({
  queryKey: ["insights", "summary-mail"],
  queryFn: () => answerOf(studioApi.GET("/api/insights/summary-mail")),
});

export function setSummaryMail(subscribed: boolean): Promise<void> {
  return completed(
    studioApi.PUT("/api/insights/summary-mail", { body: { subscribed } }),
  );
}

export function weekSpan(week: string): string {
  const start = new Date(`${week}T00:00:00Z`);
  const end = new Date(start.getTime() + 6 * 24 * 60 * 60 * 1000);
  const day = (at: Date) =>
    at.toLocaleDateString("en-GB", {
      timeZone: "UTC",
      day: "numeric",
      month: "short",
      year: "numeric",
    });
  return `${day(start)} to ${day(end)}`;
}

export function personLabel(person: InsightsPerson): string {
  return person.name ?? person.key;
}

const roleWords: Partial<Record<string, string>> = {
  student: "Student",
  faculty: "Faculty",
  researcher: "Researcher",
  admin: "Administrator",
  management: "Management",
};

export function roleName(role: string): string {
  return roleWords[role] ?? `${role.charAt(0).toUpperCase()}${role.slice(1)}`;
}

export const count = (value: number) => value.toLocaleString("en-IN");

export function counted(value: number, one: string, many: string): string {
  return `${count(value)} ${value === 1 ? one : many}`;
}
export const oneDecimal = (value: number) => value.toFixed(1);

export function share(part: number, whole: number): string {
  return whole === 0 ? "—" : `${((100 * part) / whole).toFixed(0)}%`;
}

export type InsightsReportOptions = Schemas["InsightsReportOptions"];

export const reportOptionsQuery = queryOptions({
  queryKey: ["insights", "weekly-report", "options"],
  queryFn: () => answerOf(studioApi.GET("/api/insights/weekly-report/options")),
});

export function setReportMail(subscribed: boolean): Promise<void> {
  return completed(
    studioApi.PUT("/api/insights/weekly-report/mail", { body: { subscribed } }),
  );
}

export function reportAddress(
  format: "xlsx" | "pdf",
  week: string,
  batch: string,
): string {
  const query = new URLSearchParams({ format, week });
  if (batch !== "") {
    query.set("batch", batch);
  }
  return `/api/insights/weekly-report?${query.toString()}`;
}
