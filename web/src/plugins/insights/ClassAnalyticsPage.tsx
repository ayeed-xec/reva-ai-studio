import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useMemo, useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { Select, TextInput } from "../../ui/Field";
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
  counted,
  orNoData,
  percentOf,
  shownPercent,
  studentsCsv,
  weekSpan,
} from "./api";
import { AttendanceChart, WeekTable } from "./attendance";
import { Fact, Facts, Stacked } from "./Facts";

const weekChoices = [4, 8, 12, 26].map((weeks) => ({
  value: String(weeks),
  label: `Last ${String(weeks)} weeks`,
}));

const groupColumns = (first: "Batch" | "Lab"): Column<ClassAnalyticsGroup>[] => [
  {
    header: first,
    cell: (row) => (
      <Stacked
        main={<span className="font-medium text-ink">{row.name}</span>}
        under={`${first === "Lab" ? `${row.batch_name}, ` : ""}${counted(row.sessions, "session", "sessions")}`}
      />
    ),
  },
  {
    header: "Attendance",
    cell: (row) => (
      <Stacked main={percentOf(row.attendance_rate)} under={`${count(row.joined)} joined only, ${count(row.absent)} absent`} />
    ),
    numeric: true,
  },
  { header: "Completion", cell: (row) => percentOf(row.completion_rate), numeric: true },
  { header: "Average mark", cell: (row) => shownPercent(row.average_mark_percent), numeric: true },
  {
    header: "GPU minutes",
    cell: (row) => <Stacked main={`${count(row.gpu_minutes_used)} used`} under={`of ${count(row.gpu_minutes_planned)} planned`} />,
    numeric: true,
  },
  { header: "AI-written", cell: (row) => shownPercent(row.ai_written_percent), numeric: true },
];

const studentColumns: Column<ClassAnalyticsStudent>[] = [
  {
    header: "Student",
    cell: (row) => (
      <Stacked
        main={<span className="font-medium text-ink">{row.name}</span>}
        under={`${row.roll_number ?? "No roll number"}, ${row.batch_name}`}
      />
    ),
  },
  {
    header: "Attendance",
    cell: (row) => (
      <Stacked
        main={percentOf(row.attendance_rate)}
        under={`${counted(row.sessions, "session", "sessions")}, ${count(row.absent)} absent`}
      />
    ),
    numeric: true,
  },
  { header: "Completion", cell: (row) => percentOf(row.completion_rate), numeric: true },
  { header: "Average mark", cell: (row) => shownPercent(row.average_mark_percent), numeric: true },
  { header: "AI-written", cell: (row) => shownPercent(row.ai_written_percent), numeric: true },
  {
    header: "Status",
    cell: (row) =>
      row.at_risk ? (
        <span className="flex flex-col items-start gap-1 max-sm:items-end">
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
    <div className="flex flex-col gap-4">
      <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
        <div className="w-full sm:w-72">
          <TextInput
            type="search"
            aria-label="Find a student"
            value={search}
            placeholder="Name or roll number"
            onChange={(event) => {
              setSearch(event.target.value);
            }}
          />
        </div>
        <label className="mr-auto flex h-11 items-center gap-2.5 text-sm text-text">
          <input
            type="checkbox"
            className="size-4 accent-action"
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
  const totals = figures.totals;
  return (
    <div className="flex flex-col gap-6">
      <KpiRow>
        <Kpi
          label="Attendance"
          value={orNoData(percentOf(totals.attendance_rate))}
          detail={`${count(totals.joined)} joined only, ${count(totals.absent)} absent`}
        />
        <Kpi label="Completion" value={orNoData(percentOf(totals.completion_rate))} />
        <Kpi label="Average mark" value={orNoData(shownPercent(totals.average_mark_percent))} />
        <Kpi label="Students at risk" value={count(figures.at_risk)} detail={`Out of ${counted(figures.students.length, "student", "students")}`} />
      </KpiRow>
      <Panel title="Attendance by week" description="Share of marked students who were present or completed the lab.">
        <AttendanceChart trend={figures.trend} weeks={figures.weeks} />
        {figures.trend.length === 0 ? null : (
          <details className="mt-4 text-sm">
            <summary className="cursor-pointer text-muted">Show the figures as a table</summary>
            <WeekTable caption="Attendance by week" rows={figures.trend} week={(row) => weekSpan(row.week)} />
          </details>
        )}
      </Panel>
      <Facts label="Other figures">
        <Fact label="Lab sessions" value={count(totals.sessions)} />
        <Fact
          label="GPU minutes used"
          value={count(totals.gpu_minutes_used)}
          detail={`${count(totals.gpu_minutes_planned)} planned`}
        />
        <Fact label="AI-written cells" value={orNoData(shownPercent(totals.ai_written_percent))} />
      </Facts>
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
  if (figures.totals.sessions === 0 && figures.students.length === 0) {
    return (
      <EmptyState
        title="No lab sessions in these weeks"
        detail="Attendance, completion and marks appear here once a booked lab has started. Try a longer period to see earlier labs."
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
  const query = useQuery({ ...classAnalyticsQuery(batch, weeks), placeholderData: keepPreviousData });
  const choices = query.data?.choices ?? [];
  return (
    <>
      <PageHead
        title="Class analytics"
        subtitle="Attendance is marked from lab activity and includes mentor corrections."
      />
      <div className="grid gap-3 sm:grid-cols-[16rem_12rem]">
        <Select
          aria-label="Batch"
          value={batch}
          options={[
            { value: "", label: query.data?.whole_studio === true ? "All batches" : "All my batches" },
            ...choices.map((choice) => ({ value: choice.id, label: choice.name })),
          ]}
          onChange={(event) => {
            setBatch(event.target.value);
          }}
        />
        <Select
          aria-label="Period"
          value={String(weeks)}
          options={weekChoices}
          onChange={(event) => {
            setWeeks(Number(event.target.value));
          }}
        />
      </div>
      <QueryStatus query={query} loading="Loading class analytics" failure="Class analytics could not be loaded">
        {(figures) => <Figures figures={figures} />}
      </QueryStatus>
    </>
  );
}
