import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useSearchParams } from "react-router";
import { QueryStatus } from "../../shell/QueryStatus";
import { Field, Select, TextInput } from "../../ui/Field";
import { PageHead } from "../../ui/PageHead";
import { Segmented } from "../../ui/Segmented";
import { Tabs } from "../../ui/Tabs";
import { Button } from "../../ui/Button";
import { EmptyState } from "../../ui/states";
import { filtersQuery, type InsightsFilters, type InsightsRole, type Scope } from "./api";
import {
  AiTab,
  FacultyTab,
  OverviewTab,
  ResearchersTab,
  StudentsTab,
  SummariesTab,
  TopUsersTab,
} from "./tabs";
import { STUDIO_TIME_ZONE, formatDateTime } from '../../ui/formatDate';

type Period = "7" | "30" | "90" | "custom";

const periods: readonly { value: Period; label: string }[] = [
  { value: "7", label: "7 days" },
  { value: "30", label: "30 days" },
  { value: "90", label: "90 days" },
  { value: "custom", label: "Custom" },
];

const roleNames: Partial<Record<string, string>> = {
  student: "Students",
  faculty: "Faculty",
  researcher: "Researchers",
  admin: "Administrators",
  management: "Management",
};

export function indiaDay(offset: number, from: Date = new Date()): string {
  return new Date(from.getTime() + offset * 24 * 60 * 60 * 1000).toLocaleDateString("en-CA", {
    timeZone: STUDIO_TIME_ZONE,
  });
}

function freshness(at: string | null | undefined): string {
  return at === null || at === undefined
    ? "How the studio is used across roles, batches and models."
    : `How the studio is used. Figures as of ${formatDateTime(at)}, refreshed every 15 minutes.`;
}

function Board({ filters }: { filters: InsightsFilters }) {
  const [search] = useSearchParams();
  const [period, setPeriod] = useState<Period>("30");
  const [custom, setCustom] = useState({ from: indiaDay(-29), to: indiaDay(0) });
  const [role, setRole] = useState("");
  const [cohort, setCohort] = useState("");
  const [department, setDepartment] = useState("");
  const [model, setModel] = useState("");
  const range = period === "custom" ? custom : { from: indiaDay(1 - Number(period)), to: indiaDay(0) };
  const scope: Scope = {
    ...range,
    ...(role === "" ? {} : { role: role as InsightsRole }),
    ...(cohort === "" ? {} : { cohort }),
    ...(department === "" ? {} : { department }),
    ...(model === "" ? {} : { model }),
  };
  const choices = (all: string, values: readonly { value: string; label: string }[]) => [
    { value: "", label: all },
    ...values,
  ];
  return (
    <div className="flex flex-col gap-6">
      <div className="flex flex-col gap-3 print:hidden">
        <div className="flex flex-wrap items-center gap-3">
          <Segmented label="Period" options={periods} value={period} onChange={setPeriod} />
          <div className="grid min-w-0 flex-1 basis-120 grid-cols-2 gap-3 lg:grid-cols-4">
            <Select
              aria-label="Role"
              value={role}
              onChange={(event) => {
                setRole(event.target.value);
              }}
              options={choices(
                "Everyone",
                filters.roles.map((value) => ({ value, label: roleNames[value] ?? value })),
              )}
            />
            <Select
              aria-label="Batch"
              value={cohort}
              onChange={(event) => {
                setCohort(event.target.value);
              }}
              options={choices(
                "All batches",
                filters.cohorts.map((value) => ({ value: value.id, label: value.name })),
              )}
            />
            <Select
              aria-label="Programme"
              value={department}
              onChange={(event) => {
                setDepartment(event.target.value);
              }}
              options={choices(
                "All programmes",
                filters.departments.map((value) => ({ value, label: value })),
              )}
            />
            <Select
              aria-label="Model"
              value={model}
              onChange={(event) => {
                setModel(event.target.value);
              }}
              options={choices(
                "All models",
                filters.models.map((value) => ({ value, label: value })),
              )}
            />
          </div>
        </div>
        {period === "custom" ? (
          <div className="grid gap-3 sm:grid-cols-[12rem_12rem]">
            <Field label="From">
              {(control) => (
                <TextInput
                  {...control}
                  type="date"
                  value={custom.from}
                  onChange={(event) => {
                    setCustom({ ...custom, from: event.target.value });
                  }}
                />
              )}
            </Field>
            <Field label="To">
              {(control) => (
                <TextInput
                  {...control}
                  type="date"
                  value={custom.to}
                  onChange={(event) => {
                    setCustom({ ...custom, to: event.target.value });
                  }}
                />
              )}
            </Field>
          </div>
        ) : null}
      </div>
      <Tabs
        label="Insights"
        initial={search.get("tab") ?? undefined}
        tabs={[
          { id: "overview", label: "Overview", panel: <OverviewTab scope={scope} /> },
          { id: "top", label: "Top users", panel: <TopUsersTab scope={scope} /> },
          { id: "students", label: "Students", panel: <StudentsTab scope={scope} /> },
          { id: "faculty", label: "Faculty", panel: <FacultyTab scope={scope} /> },
          { id: "researchers", label: "Researchers", panel: <ResearchersTab scope={scope} /> },
          { id: "ai", label: "AI usage", panel: <AiTab scope={scope} /> },
          { id: "summary", label: "Weekly summary", panel: <SummariesTab /> },
        ]}
      />
      <p className="max-w-[90ch] text-sm text-muted">
        {filters.names_shown
          ? "You can see people's names."
          : "People are shown by a pseudonym such as P-3F9A0C1B2D. The same person keeps the same pseudonym in every table and period. Ask an administrator if you need names."}{" "}
        Chat contents are never shown.
      </p>
    </div>
  );
}

export default function InsightsPage() {
  const filters = useQuery({
    ...filtersQuery,
    refetchInterval: (query) =>
      query.state.data?.refreshed_at === null ? 20_000 : false,
  });
  const ready = filters.data !== undefined && filters.data.refreshed_at !== null;
  return (
    <>
      <PageHead
        title="Insights"
        subtitle={freshness(filters.data?.refreshed_at)}
        actions={
          ready ? (
            <span className="print:hidden">
              <Button
                variant="primary"
                onClick={() => {
                  window.print();
                }}
              >
                Download this view (PDF)
              </Button>
            </span>
          ) : undefined
        }
      />
      <QueryStatus query={filters} loading="Loading insights" failure="Insights could not be loaded">
        {(answer) =>
          answer.refreshed_at === null ? (
            <div role="status">
              <EmptyState
                title="Working out the figures"
                detail="The studio is adding up its figures for the first time. This takes a few minutes, and they appear here on their own."
              />
            </div>
          ) : (
            <Board filters={answer} />
          )
        }
      </QueryStatus>
    </>
  );
}
