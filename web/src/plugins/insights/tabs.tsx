import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { dateSteps } from "../../ui/chartGeometry";
import { dayName } from "../../ui/DayChart";
import { formatDate } from "../../ui/formatDate";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { Panel } from "../../ui/Panel";
import { Segmented } from "../../ui/Segmented";
import { EmptyState } from "../../ui/states";
import {
  aiQuery,
  count,
  facultyQuery,
  oneDecimal,
  overviewQuery,
  personLabel,
  researchersQuery,
  share,
  studentsQuery,
  summariesQuery,
  summaryMailQuery,
  setSummaryMail,
  weekSpan,
  topUsersQuery,
  counted,
  roleName,
  orNoData,
  type InsightsAi,
  type InsightsModel,
  type InsightsOverview,
  type InsightsStudents,
  type InsightsPerson,
  type Ranking,
  type Scope,
} from "./api";
import { DayChart, PeakHours, Reading, peakReading } from "./charts";
import { Fact, Facts, Stacked } from "./Facts";
import { InsightTable, type InsightColumn } from "./InsightTable";
import { RateChart } from "./RateChart";

const joined = (...parts: readonly (string | null)[]) => parts.filter((part) => part !== null && part !== "").join(", ");

function personColumns<Row extends { person: InsightsPerson }>(): InsightColumn<Row>[] {
  return [
    {
      header: "Person",
      value: (row) => personLabel(row.person),
      show: (row) => (
        <Stacked
          main={<span className="font-medium text-ink">{personLabel(row.person)}</span>}
          under={joined(row.person.departments, row.person.cohorts)}
        />
      ),
    },
    { header: "Role", value: (row) => roleName(row.person.role) },
    { header: "Programme", exportOnly: true, value: (row) => row.person.departments },
    { header: "Batches", exportOnly: true, value: (row) => row.person.cohorts },
  ];
}

const weekFrom = (week: string) => formatDate(`${week}T00:00:00+05:30`);

function highest<Point>(points: readonly Point[], value: (point: Point) => number): Point | null {
  const [first, ...rest] = points;
  if (first === undefined) {
    return null;
  }
  const top = rest.reduce((best, point) => (value(point) > value(best) ? point : best), first);
  return value(top) > 0 ? top : null;
}

const milliseconds = (value: number | null | undefined) =>
  value === null || value === undefined ? null : Math.round(value);

function modelColumns(withLatency: boolean): InsightColumn<InsightsModel>[] {
  return [
    { header: "Model", value: (row) => row.model },
    { header: "Requests", numeric: true, value: (row) => row.requests },
    { header: "People", numeric: true, value: (row) => row.people },
    { header: "Input tokens", numeric: true, value: (row) => row.input_tokens },
    { header: "Output tokens", numeric: true, value: (row) => row.output_tokens },
    ...(withLatency
      ? [
          {
            header: "p50 (ms)",
            numeric: true,
            value: (row: InsightsModel) => milliseconds(row.p50_ms),
          },
          {
            header: "p95 (ms)",
            numeric: true, value: (row: InsightsModel) => milliseconds(row.p95_ms),
          },
        ]
      : []),
    {
      header: "Error rate",
      numeric: true,
      value: (row) =>
        row.error_rate === null ? null : `${(row.error_rate * 100).toFixed(1)}%`,
    },
  ];
}

function ActiveReading({ series }: { series: InsightsOverview["series"] }) {
  const top = highest(series, (point) => point.active);
  return top === null ? null : (
    <Reading>{`The busiest day was ${dayName(top.day)}, with ${counted(top.active, "person", "people")} active.`}</Reading>
  );
}

export function OverviewTab({ scope }: { scope: Scope }) {
  const report = useQuery({ ...overviewQuery(scope), placeholderData: keepPreviousData });
  return (
    <QueryStatus query={report} loading="Loading the overview" failure="The overview could not be loaded">
      {(overview) => (
        <div className="flex flex-col gap-6">
          <KpiRow>
            <Kpi label="Active people" value={count(overview.totals.active_users)} />
            <Kpi label="Chat turns" value={count(overview.totals.chat_turns)} />
            <Kpi label="Model requests" value={count(overview.totals.requests)} />
            <Kpi label="GPU-hours" value={oneDecimal(overview.totals.gpu_hours)} />
          </KpiRow>
          <Panel title="Daily, weekly and monthly active people">
            <ActiveReading series={overview.series} />
            <DayChart
              label="Active people by day"
              empty="Nobody used the studio in this period"
              format={count}
              lines={[
                { name: "Daily", tone: "brand", points: overview.series.map((point) => ({ date: point.day, value: point.active })) },
                { name: "Weekly", tone: "info", points: overview.series.map((point) => ({ date: point.day, value: point.weekly_active })) },
                { name: "Monthly", tone: "ok", points: overview.series.map((point) => ({ date: point.day, value: point.monthly_active })) },
              ]}
            />
          </Panel>
          <Facts label="Sign-ins">
            <Fact label="Sign-ins" value={count(overview.totals.sessions)} />
            <Fact label="New people" value={count(overview.totals.new_users)} />
          </Facts>
          <div className="grid gap-4 lg:grid-cols-2">
            <Panel title="Sign-ins and new people">
              <DayChart
                label="Sign-ins and new people by day"
                empty="No sign-ins in this period"
                format={count}
                lines={[
                  { name: "Sign-ins", tone: "brand", points: overview.series.map((point) => ({ date: point.day, value: point.sessions })) },
                  { name: "New people", tone: "info", points: overview.series.map((point) => ({ date: point.day, value: point.new_users })) },
                ]}
              />
            </Panel>
            <Panel title="GPU-hours">
              <DayChart
                label="GPU-hours by day"
                empty="No GPU use in this period"
                format={oneDecimal}
                lines={[
                  { name: "GPU-hours", tone: "warn", points: overview.series.map((point) => ({ date: point.day, value: point.gpu_hours })) },
                ]}
              />
            </Panel>
          </div>
          <InsightTable
            title="Weekly retention"
            file={`insights-retention-${overview.from}-to-${overview.to}`}
            rows={overview.retention}
            rowKey={(row) => row.week}
            empty="Nobody was active in this period"
            columns={[
              { header: "Week from", value: (row) => row.week, show: (row) => weekFrom(row.week) },
              { header: "Active", numeric: true, value: (row) => row.active },
              { header: "Also active the week before", numeric: true, value: (row) => row.returning },
              { header: "Active the week before", numeric: true, value: (row) => row.previous },
              { header: "Retained", numeric: true, value: (row) => share(row.returning, row.previous) },
            ]}
          />
        </div>
      )}
    </QueryStatus>
  );
}

const rankings: readonly { value: Ranking; label: string }[] = [
  { value: "chat_turns", label: "Chat turns" },
  { value: "tokens", label: "Tokens" },
  { value: "gpu_hours", label: "GPU-hours" },
  { value: "labs_completed", label: "Labs completed" },
  { value: "finetune_runs", label: "Fine-tune runs" },
];

export function TopUsersTab({ scope }: { scope: Scope }) {
  const [by, setBy] = useState<Ranking>("chat_turns");
  const report = useQuery({ ...topUsersQuery(scope, by), placeholderData: keepPreviousData });
  return (
    <div className="flex flex-col gap-6">
      <div className="max-w-full self-start overflow-x-auto">
        <div className="w-max">
          <Segmented label="Rank by" options={rankings} value={by} onChange={setBy} />
        </div>
      </div>
      <QueryStatus query={report} loading="Loading the top users" failure="The top users could not be loaded">
        {(top) => (
          <InsightTable
            title="Top users"
            file={`insights-top-users-by-${top.by}-${scope.from}-to-${scope.to}`}
            rows={top.rows}
            rowKey={(row) => row.person.key}
            empty="Nobody used the studio this way in this period"
            columns={[
              ...personColumns(),
              { header: "Chat turns", numeric: true, value: (row) => row.chat_turns },
              { header: "Tokens", numeric: true, value: (row) => row.tokens },
              { header: "GPU-hours", numeric: true, value: (row) => oneDecimal(row.gpu_hours) },
              { header: "Labs completed", numeric: true, value: (row) => row.labs_completed },
              { header: "Fine-tune runs", numeric: true, value: (row) => row.finetune_runs },
            ]}
          />
        )}
      </QueryStatus>
    </div>
  );
}

function GradeChart({ grades }: { grades: InsightsStudents["grades"] }) {
  const points = grades
    .map((week) => ({
      week: week.week,
      percent: week.points_possible === 0 ? null : (100 * week.points_earned) / week.points_possible,
    }))
    .sort((left, right) => left.week.localeCompare(right.week));
  const latest = points.filter((point) => point.percent !== null).at(-1);
  return (
    <>
      {latest === undefined || latest.percent === null ? null : (
        <Reading>{`The average grade was ${latest.percent.toFixed(0)}% in the week of ${dayName(latest.week)}, the latest with graded work.`}</Reading>
      )}
      <RateChart
        label="Average grade by week, as a percentage"
        empty="No work was graded in this period"
        weeks={dateSteps(points[0]?.week ?? "", points.at(-1)?.week ?? "", 7)}
        lines={[{ name: "Average grade", points }]}
      />
    </>
  );
}

export function StudentsTab({ scope }: { scope: Scope }) {
  const report = useQuery({ ...studentsQuery(scope), placeholderData: keepPreviousData });
  return (
    <QueryStatus query={report} loading="Loading students' use" failure="Students' use could not be loaded">
      {(students) => {
        const file = (name: string) => `insights-students-${name}-${scope.from}-to-${scope.to}`;
        const abandoned = [...students.labs]
          .filter((lab) => lab.abandoned > 0)
          .sort((left, right) => right.abandoned - left.abandoned);
        return (
          <div className="flex flex-col gap-6">
            <KpiRow>
              <Kpi label="Lab starts" value={count(students.totals.starts)} />
              <Kpi label="Labs completed" value={count(students.totals.completions)} />
              <Kpi
                label="Students who finished a lab"
                detail="Of students who started one"
                value={orNoData(share(students.totals.students_completed, students.totals.students_started))}
              />
              <Kpi
                label="Minutes per lab session"
                value={students.totals.starts === 0 ? "No data" : oneDecimal(students.totals.task_minutes / students.totals.starts)}
              />
            </KpiRow>
            <Panel title="Grades by week">
              <GradeChart grades={students.grades} />
            </Panel>
            <Facts label="Teaching-mode chat">
              <Fact
                label="Teaching-mode chat turns"
                value={count(students.teaching.tutor_turns)}
              />
              <Fact label="Students chatting" value={count(students.teaching.students_chatting)} />
            </Facts>
            <InsightTable
              title="Most-used labs"
              file={file("labs")}
              rows={students.labs}
              rowKey={(lab) => lab.lab_id}
              empty="No lab was started in this period"
              columns={[
                { header: "Lab", value: (lab) => lab.title },
                { header: "Starts", numeric: true, value: (lab) => lab.starts },
                { header: "Students", numeric: true, value: (lab) => lab.students },
                { header: "Completions", numeric: true, value: (lab) => lab.completions },
                { header: "Minutes on task", numeric: true, value: (lab) => Math.round(lab.task_minutes) },
              ]}
            />
            <InsightTable
              title="Abandoned labs"
              file={file("abandoned-labs")}
              rows={abandoned}
              rowKey={(lab) => lab.lab_id}
              empty="Every student who started a lab has submitted it"
              columns={[
                { header: "Lab", value: (lab) => lab.title },
                { header: "Students who started", numeric: true, value: (lab) => lab.students },
                { header: "Started but not submitted", numeric: true, value: (lab) => lab.abandoned },
                { header: "Share abandoned", numeric: true, value: (lab) => share(lab.abandoned, lab.students) },
              ]}
            />
            <InsightTable
              title="Chat use by programme"
              file={file("chat-by-programme")}
              rows={students.chat_by_department}
              rowKey={(row) => row.department}
              empty="No student used chat in this period"
              columns={[
                { header: "Programme", value: (row) => row.department },
                { header: "Chat turns", numeric: true, value: (row) => row.chat_turns },
                { header: "Students", numeric: true, value: (row) => row.people },
              ]}
            />
            <InsightTable
              title="Grades"
              file={file("grades")}
              rows={students.grades}
              rowKey={(week) => week.week}
              empty="No work was graded in this period"
              columns={[
                { header: "Week from", value: (week) => week.week, show: (week) => weekFrom(week.week) },
                { header: "Submissions graded", numeric: true, value: (week) => week.graded },
                { header: "Average grade", numeric: true, value: (week) => share(week.points_earned, week.points_possible) },
              ]}
            />
          </div>
        );
      }}
    </QueryStatus>
  );
}

export function FacultyTab({ scope }: { scope: Scope }) {
  const report = useQuery({ ...facultyQuery(scope), placeholderData: keepPreviousData });
  return (
    <QueryStatus query={report} loading="Loading faculty's use" failure="Faculty's use could not be loaded">
      {(faculty) => (
        <div className="flex flex-col gap-6">
          <InsightTable
            title="Faculty"
            file={`insights-faculty-${scope.from}-to-${scope.to}`}
            rows={faculty.rows}
            rowKey={(row) => row.person.key}
            empty="No faculty match these filters"
            columns={[
              ...personColumns(),
              { header: "Labs authored", numeric: true, value: (row) => row.labs_authored },
              { header: "Lab edits", numeric: true, value: (row) => row.lab_edits },
              { header: "Assignments", numeric: true, value: (row) => row.assignments },
              { header: "Class bookings", numeric: true, value: (row) => row.class_slots },
              { header: "Class hours booked", numeric: true, value: (row) => oneDecimal(row.class_hours) },
            ]}
          />
          <InsightTable
            title="Student engagement by batch"
            file={`insights-batches-${scope.from}-to-${scope.to}`}
            rows={faculty.classes}
            rowKey={(row) => row.cohort_id}
            empty="No batch matches these filters"
            columns={[
              { header: "Batch", value: (row) => row.cohort },
              { header: "Programme", value: (row) => row.department },
              { header: "Students", numeric: true, value: (row) => row.enrolled },
              { header: "Active", numeric: true, value: (row) => row.active },
              { header: "Engaged", numeric: true, value: (row) => share(row.active, row.enrolled) },
              { header: "Labs completed", numeric: true, value: (row) => row.lab_completions },
              { header: "Chat turns", numeric: true, value: (row) => row.chat_turns },
              { header: "Average grade", numeric: true, value: (row) => share(row.points_earned, row.points_possible) },
            ]}
          />
        </div>
      )}
    </QueryStatus>
  );
}

export function ResearchersTab({ scope }: { scope: Scope }) {
  const report = useQuery({ ...researchersQuery(scope), placeholderData: keepPreviousData });
  return (
    <QueryStatus query={report} loading="Loading researchers' use" failure="Researchers' use could not be loaded">
      {(researchers) => {
        const sum = (pick: (row: (typeof researchers.rows)[number]) => number) =>
          researchers.rows.reduce((total, row) => total + pick(row), 0);
        const finished = sum((row) => row.finetune_succeeded + row.finetune_failed);
        return (
          <div className="flex flex-col gap-6">
            <KpiRow>
              <Kpi label="GPU-hours" value={oneDecimal(sum((row) => row.gpu_hours))} />
              <Kpi label="Bookings" value={count(sum((row) => row.bookings))} />
              <Kpi label="Fine-tune runs" value={count(sum((row) => row.finetune_runs))} />
              <Kpi
                label="Fine-tune success rate"
                value={orNoData(share(sum((row) => row.finetune_succeeded), finished))}
                detail="Of runs that have finished"
              />
            </KpiRow>
            <Facts label="Datasets and models">
              <Fact label="Datasets added" value={count(sum((row) => row.datasets))} />
              <Fact label="Model requests" value={count(sum((row) => row.requests))} />
            </Facts>
            <InsightTable
              title="Researchers"
              file={`insights-researchers-${scope.from}-to-${scope.to}`}
              rows={researchers.rows}
              rowKey={(row) => row.person.key}
              empty="No researchers match these filters"
              columns={[
                ...personColumns(),
                { header: "GPU-hours", numeric: true, value: (row) => oneDecimal(row.gpu_hours) },
                { header: "Bookings", numeric: true, value: (row) => row.bookings },
                {
                  header: "Fine-tune runs",
                  numeric: true,
                  value: (row) => row.finetune_runs,
                  show: (row) => (
                    <Stacked
                      main={count(row.finetune_runs)}
                      under={row.finetune_runs === 0 ? "" : `${count(row.finetune_succeeded)} succeeded, ${count(row.finetune_failed)} failed`}
                    />
                  ),
                },
                { header: "Succeeded", exportOnly: true, numeric: true, value: (row) => row.finetune_succeeded },
                { header: "Failed", exportOnly: true, numeric: true, value: (row) => row.finetune_failed },
                { header: "Datasets", numeric: true, value: (row) => row.datasets },
                { header: "Model requests", numeric: true, value: (row) => row.requests },
              ]}
            />
            <InsightTable
              title="Models researchers used"
              file={`insights-researcher-models-${scope.from}-to-${scope.to}`}
              rows={researchers.models}
              rowKey={(row) => row.model}
              empty="No researcher used a model in this period"
              columns={modelColumns(false)}
            />
          </div>
        );
      }}
    </QueryStatus>
  );
}

function PeakReading({ counts }: { counts: InsightsAi["peak_hours"] }) {
  const reading = peakReading(counts);
  return reading === null ? null : <Reading>{reading}</Reading>;
}

export function AiTab({ scope }: { scope: Scope }) {
  const report = useQuery({ ...aiQuery(scope), placeholderData: keepPreviousData });
  return (
    <QueryStatus query={report} loading="Loading AI usage" failure="AI usage could not be loaded">
      {(ai) => (
        <div className="flex flex-col gap-6">
          <KpiRow>
            <Kpi label="Model requests" value={count(ai.models.reduce((total, row) => total + row.requests, 0))} />
            <Kpi
              label="Tokens"
              value={count(ai.models.reduce((total, row) => total + row.input_tokens + row.output_tokens, 0))}
              detail="Input and output together"
            />
            <Kpi label="Models used" value={count(ai.models.filter((row) => row.requests > 0).length)} />
          </KpiRow>
          <Panel title="Peak hours">
            <PeakReading counts={ai.peak_hours} />
            <PeakHours counts={ai.peak_hours} />
          </Panel>
          <InsightTable
            title="Requests by model"
            file={`insights-models-${scope.from}-to-${scope.to}`}
            rows={ai.models}
            rowKey={(row) => row.model}
            empty="No model requests in this period"
            columns={modelColumns(true)}
          />
          <InsightTable
            title="Chat attachments by type"
            file={`insights-attachments-${scope.from}-to-${scope.to}`}
            rows={ai.attachments}
            rowKey={(row) => row.kind}
            empty="Nobody attached a file to a chat in this period"
            columns={[
              { header: "Type", value: (row) => row.kind },
              { header: "Attachments", numeric: true, value: (row) => row.attachments },
              { header: "People", numeric: true, value: (row) => row.people },
            ]}
          />
        </div>
      )}
    </QueryStatus>
  );
}

function SummaryMail() {
  const client = useQueryClient();
  const mail = useQuery(summaryMailQuery);
  const change = useMutation({
    mutationFn: setSummaryMail,
    onSuccess: (_, subscribed) => {
      client.setQueryData(summaryMailQuery.queryKey, { subscribed });
    },
  });
  if (mail.data === undefined) {
    return null;
  }
  return (
    <div className="flex flex-col gap-1 print:hidden">
      <label className="flex items-center gap-2 text-sm text-text">
        <input
          type="checkbox"
          className="size-4 accent-action"
          checked={mail.data.subscribed}
          disabled={change.isPending}
          onChange={(event) => {
            change.mutate(event.target.checked);
          }}
        />
        Email me each weekly summary
      </label>
      {change.isError ? (
        <p role="alert" className="text-sm text-err">
          Your choice could not be saved. Try again in a minute.
        </p>
      ) : null}
    </div>
  );
}

export function SummariesTab() {
  const report = useQuery(summariesQuery);
  return (
    <div className="flex flex-col gap-6">
      <SummaryMail />
      <QueryStatus
        query={report}
        loading="Loading the weekly summaries"
        failure="The weekly summaries could not be loaded"
      >
        {({ summaries }) =>
          summaries.length === 0 ? (
            <EmptyState
              title="No weekly summary yet"
              detail="The researcher model writes one each Monday for the week before, once the figures are refreshed."
            />
          ) : (
            <div className="flex flex-col gap-6">
              <p className="text-sm text-muted">
                Each summary covers Monday to Sunday, India time. This week so far is on the Overview tab.
              </p>
              {summaries.map((summary) => (
                <Panel key={summary.week} title={`Complete week: ${weekSpan(summary.week)}`}>
                  <p className="max-w-[75ch] whitespace-pre-wrap text-base text-text">{summary.text}</p>
                  <p className="mt-3 text-xs text-muted">
                    Written by {summary.model} from totals only. No names, prompts or chat contents were sent to it.
                  </p>
                </Panel>
              ))}
            </div>
          )
        }
      </QueryStatus>
    </div>
  );
}
