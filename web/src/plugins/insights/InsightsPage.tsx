import { useQuery } from "@tanstack/react-query";
import { useState } from "react";
import { useSearchParams } from "react-router";
import { QueryStatus } from "../../shell/QueryStatus";
import { Field, Select, TextInput } from "../../ui/Field";
import { PageHead } from "../../ui/PageHead";
import { Segmented } from "../../ui/Segmented";
import { Tabs } from "../../ui/Tabs";
import { Button } from "../../ui/Button";
import { Panel } from "../../ui/Panel";
import {
  filtersQuery,
  type InsightsFilters,
  type InsightsRole,
  type Scope,
} from "./api";
import {
  AiTab,
  FacultyTab,
  OverviewTab,
  ResearchersTab,
  StudentsTab,
  SummariesTab,
  TopUsersTab,
} from "./tabs";
import { formatDateTime } from "../../ui/formatDate";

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
  return new Date(
    from.getTime() + offset * 24 * 60 * 60 * 1000,
  ).toLocaleDateString("en-CA", {
    timeZone: "Asia/Kolkata",
  });
}

function refreshedLabel(at: string | null | undefined): string {
  if (at === null || at === undefined) {
    return "The figures have not been worked out yet; the first refresh starts now and takes a few minutes.";
  }
  const when = formatDateTime(at);
  return `Figures as of ${when}, refreshed every 15 minutes.`;
}

function Board({ filters }: { filters: InsightsFilters }) {
  const [search] = useSearchParams();
  const [period, setPeriod] = useState<Period>("30");
  const [custom, setCustom] = useState({
    from: indiaDay(-29),
    to: indiaDay(0),
  });
  const [role, setRole] = useState("");
  const [cohort, setCohort] = useState("");
  const [department, setDepartment] = useState("");
  const [model, setModel] = useState("");
  const range =
    period === "custom"
      ? custom
      : { from: indiaDay(1 - Number(period)), to: indiaDay(0) };
  const scope: Scope = {
    ...range,
    ...(role === "" ? {} : { role: role as InsightsRole }),
    ...(cohort === "" ? {} : { cohort }),
    ...(department === "" ? {} : { department }),
    ...(model === "" ? {} : { model }),
  };
  const choices = (
    all: string,
    values: readonly { value: string; label: string }[],
  ) => [{ value: "", label: all }, ...values];
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted">
        {refreshedLabel(filters.refreshed_at)}{" "}
        {filters.names_shown
          ? "You can see people's names."
          : "People are shown by a pseudonym such as P-3F9A0C1B2D instead of their name. The same person keeps the same pseudonym in every table and period, so you can follow them without knowing who they are. Ask an administrator if you need names."}{" "}
        Chat contents are never shown.
      </p>
      <div className="flex flex-wrap items-end gap-3">
        <Segmented
          label="Period"
          options={periods}
          value={period}
          onChange={setPeriod}
        />
        {period === "custom" ? (
          <>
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
          </>
        ) : null}
        <Field label="Role">
          {(control) => (
            <Select
              {...control}
              value={role}
              onChange={(event) => {
                setRole(event.target.value);
              }}
              options={choices(
                "Everyone",
                filters.roles.map((value) => ({
                  value,
                  label: roleNames[value] ?? value,
                })),
              )}
            />
          )}
        </Field>
        <Field label="Batch">
          {(control) => (
            <Select
              {...control}
              value={cohort}
              onChange={(event) => {
                setCohort(event.target.value);
              }}
              options={choices(
                "All batches",
                filters.cohorts.map((value) => ({
                  value: value.id,
                  label: value.name,
                })),
              )}
            />
          )}
        </Field>
        <Field label="Programme">
          {(control) => (
            <Select
              {...control}
              value={department}
              onChange={(event) => {
                setDepartment(event.target.value);
              }}
              options={choices(
                "All programmes",
                filters.departments.map((value) => ({ value, label: value })),
              )}
            />
          )}
        </Field>
        <Field label="Model">
          {(control) => (
            <Select
              {...control}
              value={model}
              onChange={(event) => {
                setModel(event.target.value);
              }}
              options={choices(
                "All models",
                filters.models.map((value) => ({ value, label: value })),
              )}
            />
          )}
        </Field>
      </div>
      {filters.refreshed_at === null ? (
        <Panel title="Working out the figures">
          <p role="status" className="text-sm text-text">
            The studio is adding up its figures for the first time. This takes a
            few minutes; the tables appear here on their own when it is done.
          </p>
        </Panel>
      ) : (
        <Tabs
          label="Insights"
          initial={search.get("tab") ?? undefined}
          tabs={[
            {
              id: "overview",
              label: "Overview",
              panel: <OverviewTab scope={scope} />,
            },
            {
              id: "top",
              label: "Top users",
              panel: <TopUsersTab scope={scope} />,
            },
            {
              id: "students",
              label: "Students",
              panel: <StudentsTab scope={scope} />,
            },
            {
              id: "faculty",
              label: "Faculty",
              panel: <FacultyTab scope={scope} />,
            },
            {
              id: "researchers",
              label: "Researchers",
              panel: <ResearchersTab scope={scope} />,
            },
            { id: "ai", label: "AI usage", panel: <AiTab scope={scope} /> },
            { id: "summary", label: "Weekly summary", panel: <SummariesTab /> },
          ]}
        />
      )}
    </div>
  );
}

export default function InsightsPage() {
  const filters = useQuery({
    ...filtersQuery,
    refetchInterval: (query) =>
      query.state.data?.refreshed_at === null ? 20_000 : false,
  });
  return (
    <div className="flex flex-col gap-5">
      <PageHead
        title="Insights"
        subtitle="How the studio is used across roles, batches and models, from figures worked out every 15 minutes."
        actions={
          <Button
            onClick={() => {
              window.print();
            }}
          >
            Download this view (PDF)
          </Button>
        }
      />
      <QueryStatus
        query={filters}
        loading="Loading insights"
        failure="Insights could not be loaded"
      >
        {(answer) => <Board filters={answer} />}
      </QueryStatus>
    </div>
  );
}
