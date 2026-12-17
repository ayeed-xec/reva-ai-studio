import { useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { Field, Select, TextInput } from "../../ui/Field";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { type Column, Table } from "../../ui/Table";
import { Tabs } from "../../ui/Tabs";
import { EmptyState } from "../../ui/states";
import {
  type ClassAnalytics,
  type ClassAnalyticsGroup,
  type ClassAnalyticsStudent,
  classAnalyticsQuery,
  count,
  percentOf,
  shownPercent,
  studentsCsv,
  weekSpan,
} from "./api";
import { DayChart } from "./charts";

const weekChoices = [4, 8, 12, 26].map((weeks) => ({
  value: String(weeks),
  label: `Last ${String(weeks)} weeks`,
}));

const groupColumns = (first: string): Column<ClassAnalyticsGroup>[] => [
  { header: first, cell: (row) => row.name },
  ...(first === "Lab" ? [{ header: "Batch", cell: (row: ClassAnalyticsGroup) => row.batch_name }] : []),
  { header: "Sessions", cell: (row) => count(row.sessions), numeric: true },
  { header: "Attendance", cell: (row) => percentOf(row.attendance_rate), numeric: true },
  { header: "Completion", cell: (row) => percentOf(row.completion_rate), numeric: true },
  { header: "Joined only", cell: (row) => count(row.joined), numeric: true },
  { header: "Absent", cell: (row) => count(row.absent), numeric: true },
  { header: "Average mark", cell: (row) => shownPercent(row.average_mark_percent), numeric: true },
  {
    header: "GPU minutes used / planned",
    cell: (row) => `${count(row.gpu_minutes_used)} / ${count(row.gpu_minutes_planned)}`,
    numeric: true,
  },
  { header: "AI-written", cell: (row) => shownPercent(row.ai_written_percent), numeric: true },
];

const studentColumns: Column<ClassAnalyticsStudent>[] = [
  {
    header: "Student",
    cell: (row) => (
      <span className="flex flex-col">
        <span>{row.name}</span>
        <span className="text-xs text-muted">{row.roll_number ?? "No roll number"}</span>
      </span>
    ),
  },
  { header: "Batch", cell: (row) => row.batch_name },
  { header: "Sessions", cell: (row) => count(row.sessions), numeric: true },
  { header: "Attendance", cell: (row) => percentOf(row.attendance_rate), numeric: true },
  { header: "Completion", cell: (row) => percentOf(row.completion_rate), numeric: true },
  { header: "Absent", cell: (row) => count(row.absent), numeric: true },
  { header: "Average mark", cell: (row) => shownPercent(row.average_mark_percent), numeric: true },
  { header: "AI-written", cell: (row) => shownPercent(row.ai_written_percent), numeric: true },
  {
    header: "Status",
    cell: (row) =>
      row.at_risk ? (
        <span className="flex flex-col items-start gap-1">
          <Pill tone="warn">At risk</Pill>
          <span className="text-xs text-muted">{row.reasons.join(". ")}</span>
        </span>
      ) : (
        <Pill tone="ok">On track</Pill>
      ),
  },
];

function saveCsv(students: readonly ClassAnalyticsStudent[]) {
  const blob = new Blob([studentsCsv(students)], { type: "text/csv" });
  const address = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = address;
  link.download = "class-analytics-students.csv";
  link.click();
  URL.revokeObjectURL(address);
}

function Students({ figures }: { figures: ClassAnalytics }) {
  const [search, setSearch] = useState("");
  const [onlyAtRisk, setOnlyAtRisk] = useState(false);
  const shown = useMemo(() => {
    const words = search.trim().toLowerCase();
    return figures.students.filter(
      (student) =>
        (!onlyAtRisk || student.at_risk) &&
        (words === "" ||
          student.name.toLowerCase().includes(words) ||
          (student.roll_number ?? "").toLowerCase().includes(words)),
    );
  }, [figures.students, onlyAtRisk, search]);
  if (figures.students.length === 0) {
    return (
      <EmptyState
        title="No attendance marked yet"
        detail="Students appear here once a lab in these weeks has started and attendance is marked."
      />
    );
  }
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-end gap-3">
        <Field label="Find a student">
          {(control) => (
            <TextInput
              {...control}
              value={search}
              placeholder="Name or roll number"
              onChange={(event) => {
                setSearch(event.target.value);
              }}
            />
          )}
        </Field>
        <label className="flex h-8.5 items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={onlyAtRisk}
            onChange={(event) => {
              setOnlyAtRisk(event.target.checked);
            }}
          />
          Only students at risk
        </label>
        <Button
          onClick={() => {
            saveCsv(shown);
          }}
        >
          Download CSV
        </Button>
      </div>
      {shown.length === 0 ? (
        <EmptyState title="No student matches" detail="Clear the search or the at-risk filter." />
      ) : (
        <Table caption="Students" columns={studentColumns} rows={shown} rowKey={(row) => `${row.batch_id}-${row.user_id}`} />
      )}
    </div>
  );
}

function Overview({ figures }: { figures: ClassAnalytics }) {
  const names = [...new Set(figures.trend.map((point) => point.batch_name))];
  const tones = ["brand", "info", "ok", "warn", "err"] as const;
  const lines = names.map((name, index) => ({
    name,
    tone: tones[index % tones.length] ?? "brand",
    points: figures.trend
      .filter((point) => point.batch_name === name)
      .map((point) => ({ date: point.week, value: Math.round((point.attendance_rate ?? 0) * 100) })),
  }));
  const totals = figures.totals;
  return (
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi label="Lab sessions" value={count(totals.sessions)} />
        <Kpi
          label="Attendance"
          value={percentOf(totals.attendance_rate)}
          detail={`${count(totals.joined)} joined only, ${count(totals.absent)} absent`}
        />
        <Kpi label="Completion" value={percentOf(totals.completion_rate)} />
        <Kpi label="Average mark" value={shownPercent(totals.average_mark_percent)} />
        <Kpi
          label="GPU minutes used"
          value={count(totals.gpu_minutes_used)}
          detail={`${count(totals.gpu_minutes_planned)} planned`}
        />
        <Kpi label="AI-written cells" value={shownPercent(totals.ai_written_percent)} />
        <Kpi label="Students at risk" value={count(figures.at_risk)} />
      </KpiRow>
      <Panel title="Attendance by week" description="Share of marked students who were present or completed the lab.">
        <DayChart label="Attendance rate by week" lines={lines} empty="No lab sessions in these weeks" format={(value) => `${String(value)}%`} every="week" />
        {figures.trend.length === 0 ? null : (
          <details className="mt-3 text-sm">
            <summary className="cursor-pointer text-muted">Show the figures as a table</summary>
            <Table
              caption="Attendance by week"
              columns={[
                { header: "Week", cell: (row) => weekSpan(row.week) },
                { header: "Batch", cell: (row) => row.batch_name },
                { header: "Sessions", cell: (row) => count(row.sessions), numeric: true },
                { header: "Attendance", cell: (row) => percentOf(row.attendance_rate), numeric: true },
                { header: "Completion", cell: (row) => percentOf(row.completion_rate), numeric: true },
              ]}
              rows={figures.trend}
              rowKey={(row) => `${row.week}-${row.batch_id}`}
            />
          </details>
        )}
      </Panel>
      {figures.batches.length === 0 ? null : (
        <Table caption="Batches" columns={groupColumns("Batch")} rows={figures.batches} rowKey={(row) => row.id} />
      )}
    </div>
  );
}

function Figures({ figures }: { figures: ClassAnalytics }) {
  if (!figures.whole_studio && figures.choices.length === 0) {
    return (
      <EmptyState
        title="You do not mentor any batch yet"
        detail="Class analytics cover the batches you mentor. Ask an administrator to add you to a batch."
      />
    );
  }
  return (
    <Tabs
      label="Class analytics"
      tabs={[
        { id: "overview", label: "Overview", panel: <Overview figures={figures} /> },
        {
          id: "labs",
          label: "Labs",
          panel:
            figures.labs.length === 0 ? (
              <EmptyState title="No lab sessions in these weeks" detail="Labs appear once a booked lab has started." />
            ) : (
              <Table caption="Labs" columns={groupColumns("Lab")} rows={figures.labs} rowKey={(row) => row.id} />
            ),
        },
        { id: "students", label: `Students (${count(figures.students.length)})`, panel: <Students figures={figures} /> },
      ]}
    />
  );
}

export default function ClassAnalyticsPage() {
  const [batch, setBatch] = useState("");
  const [weeks, setWeeks] = useState(8);
  const query = useQuery(classAnalyticsQuery(batch, weeks));
  const choices = query.data?.choices ?? [];
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Class analytics"
        subtitle="Attendance is marked automatically from lab activity; mentor corrections are counted as recorded."
      />
      <div className="grid gap-3 sm:grid-cols-2 lg:max-w-xl">
        <Field label="Batch">
          {(control) => (
            <Select
              {...control}
              value={batch}
              options={[
                { value: "", label: query.data?.whole_studio === true ? "All batches" : "All my batches" },
                ...choices.map((choice) => ({ value: choice.id, label: choice.name })),
              ]}
              onChange={(event) => {
                setBatch(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Period">
          {(control) => (
            <Select
              {...control}
              value={String(weeks)}
              options={weekChoices}
              onChange={(event) => {
                setWeeks(Number(event.target.value));
              }}
            />
          )}
        </Field>
      </div>
      <QueryStatus query={query} loading="Loading class analytics" failure="Class analytics could not be loaded">
        {(figures) => <Figures figures={figures} />}
      </QueryStatus>
    </div>
  );
}
