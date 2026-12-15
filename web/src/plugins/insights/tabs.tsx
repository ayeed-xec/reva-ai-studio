import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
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
  type InsightsModel,
  type InsightsPerson,
  type Ranking,
  type Scope,
} from "./api";
import { DayChart, PeakHours } from "./charts";
import { InsightTable, type InsightColumn } from "./InsightTable";

function personColumns<
  Row extends { person: InsightsPerson },
>(): InsightColumn<Row>[] {
  return [
    { header: "Person", value: (row) => personLabel(row.person) },
    { header: "Role", value: (row) => roleName(row.person.role) },
    { header: "Programme", value: (row) => row.person.departments },
    { header: "Batches", value: (row) => row.person.cohorts },
  ];
}

const milliseconds = (value: number | null | undefined) =>
  value === null || value === undefined ? null : Math.round(value);

function modelColumns(withLatency: boolean): InsightColumn<InsightsModel>[] {
  return [
    { header: "Model", value: (row) => row.model },
    { header: "Requests", numeric: true, value: (row) => row.requests },
    { header: "People", numeric: true, value: (row) => row.people },
    { header: "Input tokens", numeric: true, value: (row) => row.input_tokens },
    {
      header: "Output tokens",
      numeric: true,
      value: (row) => row.output_tokens,
    },
    ...(withLatency
      ? [
          {
            header: "p50 (ms)",
            numeric: true,
            value: (row: InsightsModel) => milliseconds(row.p50_ms),
          },
          {
            header: "p95 (ms)",
            numeric: true,
            value: (row: InsightsModel) => milliseconds(row.p95_ms),
          },
        ]
      : []),
    {
      header: "Error rate",
      numeric: true,
      value: (row) =>
        row.error_rate === null
          ? null
          : `${(row.error_rate * 100).toFixed(1)}%`,
    },
  ];
}

export function OverviewTab({ scope }: { scope: Scope }) {
  const report = useQuery({
    ...overviewQuery(scope),
    placeholderData: keepPreviousData,
  });
  return (
    <QueryStatus
      query={report}
      loading="Loading the overview"
      failure="The overview could not be loaded"
    >
      {(overview) => (
        <div className="flex flex-col gap-4">
          <KpiRow>
            <Kpi
              label="Active people"
              value={count(overview.totals.active_users)}
            />
            <Kpi label="New people" value={count(overview.totals.new_users)} />
            <Kpi label="Sign-ins" value={count(overview.totals.sessions)} />
            <Kpi
              label="GPU-hours"
              value={oneDecimal(overview.totals.gpu_hours)}
            />
            <Kpi label="Chat turns" value={count(overview.totals.chat_turns)} />
            <Kpi
              label="Model requests"
              value={count(overview.totals.requests)}
            />
          </KpiRow>
          <Panel title="Daily, weekly and monthly active people">
            <DayChart
              label="Active people by day"
              empty="Nobody used the studio in this period"
              format={count}
              lines={[
                {
                  name: "Daily",
                  tone: "brand",
                  points: overview.series.map((point) => ({
                    date: point.day,
                    value: point.active,
                  })),
                },
                {
                  name: "Weekly",
                  tone: "info",
                  points: overview.series.map((point) => ({
                    date: point.day,
                    value: point.weekly_active,
                  })),
                },
                {
                  name: "Monthly",
                  tone: "ok",
                  points: overview.series.map((point) => ({
                    date: point.day,
                    value: point.monthly_active,
                  })),
                },
              ]}
            />
          </Panel>
          <div className="grid gap-4 lg:grid-cols-2">
            <Panel title="Sign-ins and new people">
              <DayChart
                label="Sign-ins and new people by day"
                empty="No sign-ins in this period"
                format={count}
                lines={[
                  {
                    name: "Sign-ins",
                    tone: "brand",
                    points: overview.series.map((point) => ({
                      date: point.day,
                      value: point.sessions,
                    })),
                  },
                  {
                    name: "New people",
                    tone: "info",
                    points: overview.series.map((point) => ({
                      date: point.day,
                      value: point.new_users,
                    })),
                  },
                ]}
              />
            </Panel>
            <Panel title="GPU-hours">
              <DayChart
                label="GPU-hours by day"
                empty="No GPU use in this period"
                format={oneDecimal}
                lines={[
                  {
                    name: "GPU-hours",
                    tone: "warn",
                    points: overview.series.map((point) => ({
                      date: point.day,
                      value: point.gpu_hours,
                    })),
                  },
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
              { header: "Week from", value: (row) => row.week },
              { header: "Active", numeric: true, value: (row) => row.active },
              {
                header: "Also active the week before",
                numeric: true,
                value: (row) => row.returning,
              },
              {
                header: "Active the week before",
                numeric: true,
                value: (row) => row.previous,
              },
              {
                header: "Retained",
                numeric: true,
                value: (row) => share(row.returning, row.previous),
              },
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
  const report = useQuery({
    ...topUsersQuery(scope, by),
    placeholderData: keepPreviousData,
  });
  return (
    <div className="flex flex-col gap-4">
      <Segmented
        label="Rank by"
        options={rankings}
        value={by}
        onChange={setBy}
      />
      <QueryStatus
        query={report}
        loading="Loading the top users"
        failure="The top users could not be loaded"
      >
        {(top) => (
          <InsightTable
            title="Top users"
            file={`insights-top-users-by-${top.by}-${scope.from}-to-${scope.to}`}
            rows={top.rows}
            rowKey={(row) => row.person.key}
            empty="Nobody used the studio this way in this period"
            columns={[
              ...personColumns(),
              {
                header: "Chat turns",
                numeric: true,
                value: (row) => row.chat_turns,
              },
              { header: "Tokens", numeric: true, value: (row) => row.tokens },
              {
                header: "GPU-hours",
                numeric: true,
                value: (row) => oneDecimal(row.gpu_hours),
              },
              {
                header: "Labs completed",
                numeric: true,
                value: (row) => row.labs_completed,
              },
              {
                header: "Fine-tune runs",
                numeric: true,
                value: (row) => row.finetune_runs,
              },
            ]}
          />
        )}
      </QueryStatus>
    </div>
  );
}

export function StudentsTab({ scope }: { scope: Scope }) {
  const report = useQuery({
    ...studentsQuery(scope),
    placeholderData: keepPreviousData,
  });
  return (
    <QueryStatus
      query={report}
      loading="Loading students' use"
      failure="Students' use could not be loaded"
    >
      {(students) => {
        const file = (name: string) =>
          `insights-students-${name}-${scope.from}-to-${scope.to}`;
        const abandoned = [...students.labs]
          .filter((lab) => lab.abandoned > 0)
          .sort((left, right) => right.abandoned - left.abandoned);
        return (
          <div className="flex flex-col gap-4">
            <KpiRow>
              <Kpi label="Lab starts" value={count(students.totals.starts)} />
              <Kpi
                label="Labs completed"
                value={count(students.totals.completions)}
              />
              <Kpi
                label="Students who finished a lab they started"
                value={share(
                  students.totals.students_completed,
                  students.totals.students_started,
                )}
              />
              <Kpi
                label="Minutes per lab session"
                value={
                  students.totals.starts === 0
                    ? "—"
                    : oneDecimal(
                        students.totals.task_minutes / students.totals.starts,
                      )
                }
              />
              <Kpi
                label="Teaching-mode chat turns"
                value={count(students.teaching.tutor_turns)}
                detail={`${counted(students.teaching.students_chatting, "student", "students")} chatting`}
              />
            </KpiRow>
            <InsightTable
              title="Most-used labs"
              file={file("labs")}
              rows={students.labs}
              rowKey={(lab) => lab.lab_id}
              empty="No lab was started in this period"
              columns={[
                { header: "Lab", value: (lab) => lab.title },
                { header: "Starts", numeric: true, value: (lab) => lab.starts },
                {
                  header: "Students",
                  numeric: true,
                  value: (lab) => lab.students,
                },
                {
                  header: "Completions",
                  numeric: true,
                  value: (lab) => lab.completions,
                },
                {
                  header: "Minutes on task",
                  numeric: true,
                  value: (lab) => Math.round(lab.task_minutes),
                },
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
                {
                  header: "Students who started",
                  numeric: true,
                  value: (lab) => lab.students,
                },
                {
                  header: "Started but not submitted",
                  numeric: true,
                  value: (lab) => lab.abandoned,
                },
                {
                  header: "Share abandoned",
                  numeric: true,
                  value: (lab) => share(lab.abandoned, lab.students),
                },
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
                {
                  header: "Chat turns",
                  numeric: true,
                  value: (row) => row.chat_turns,
                },
                {
                  header: "Students",
                  numeric: true,
                  value: (row) => row.people,
                },
              ]}
            />
            <Panel title="Grades by week">
              <DayChart
                label="Average grade by week, as a percentage"
                empty="No work was graded in this period"
                every="week"
                format={(value) => `${value.toFixed(0)}%`}
                lines={[
                  {
                    name: "Average grade (%)",
                    tone: "ok",
                    points: students.grades.map((week) => ({
                      date: week.week,
                      value:
                        week.points_possible === 0
                          ? 0
                          : (100 * week.points_earned) / week.points_possible,
                    })),
                  },
                ]}
              />
            </Panel>
            <InsightTable
              title="Grades"
              file={file("grades")}
              rows={students.grades}
              rowKey={(week) => week.week}
              empty="No work was graded in this period"
              columns={[
                { header: "Week from", value: (week) => week.week },
                {
                  header: "Submissions graded",
                  numeric: true,
                  value: (week) => week.graded,
                },
                {
                  header: "Average grade",
                  numeric: true,
                  value: (week) =>
                    share(week.points_earned, week.points_possible),
                },
              ]}
            />
          </div>
        );
      }}
    </QueryStatus>
  );
}

export function FacultyTab({ scope }: { scope: Scope }) {
  const report = useQuery({
    ...facultyQuery(scope),
    placeholderData: keepPreviousData,
  });
  return (
    <QueryStatus
      query={report}
      loading="Loading faculty's use"
      failure="Faculty's use could not be loaded"
    >
      {(faculty) => (
        <div className="flex flex-col gap-4">
          <InsightTable
            title="Faculty"
            file={`insights-faculty-${scope.from}-to-${scope.to}`}
            rows={faculty.rows}
            rowKey={(row) => row.person.key}
            empty="No faculty match these filters"
            columns={[
              ...personColumns(),
              {
                header: "Labs authored",
                numeric: true,
                value: (row) => row.labs_authored,
              },
              {
                header: "Lab edits",
                numeric: true,
                value: (row) => row.lab_edits,
              },
              {
                header: "Assignments",
                numeric: true,
                value: (row) => row.assignments,
              },
              {
                header: "Class bookings",
                numeric: true,
                value: (row) => row.class_slots,
              },
              {
                header: "Class hours booked",
                numeric: true,
                value: (row) => oneDecimal(row.class_hours),
              },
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
              {
                header: "Students",
                numeric: true,
                value: (row) => row.enrolled,
              },
              { header: "Active", numeric: true, value: (row) => row.active },
              {
                header: "Engaged",
                numeric: true,
                value: (row) => share(row.active, row.enrolled),
              },
              {
                header: "Labs completed",
                numeric: true,
                value: (row) => row.lab_completions,
              },
              {
                header: "Chat turns",
                numeric: true,
                value: (row) => row.chat_turns,
              },
              {
                header: "Average grade",
                numeric: true,
                value: (row) => share(row.points_earned, row.points_possible),
              },
            ]}
          />
        </div>
      )}
    </QueryStatus>
  );
}

export function ResearchersTab({ scope }: { scope: Scope }) {
  const report = useQuery({
    ...researchersQuery(scope),
    placeholderData: keepPreviousData,
  });
  return (
    <QueryStatus
      query={report}
      loading="Loading researchers' use"
      failure="Researchers' use could not be loaded"
    >
      {(researchers) => {
        const sum = (
          pick: (row: (typeof researchers.rows)[number]) => number,
        ) => researchers.rows.reduce((total, row) => total + pick(row), 0);
        const finished = sum(
          (row) => row.finetune_succeeded + row.finetune_failed,
        );
        return (
          <div className="flex flex-col gap-4">
            <KpiRow>
              <Kpi
                label="GPU-hours"
                value={oneDecimal(sum((row) => row.gpu_hours))}
              />
              <Kpi label="Bookings" value={count(sum((row) => row.bookings))} />
              <Kpi
                label="Fine-tune runs"
                value={count(sum((row) => row.finetune_runs))}
              />
              <Kpi
                label="Fine-tune success rate"
                value={share(
                  sum((row) => row.finetune_succeeded),
                  finished,
                )}
                detail="Of runs that have finished"
              />
              <Kpi
                label="Datasets added"
                value={count(sum((row) => row.datasets))}
              />
            </KpiRow>
            <InsightTable
              title="Researchers"
              file={`insights-researchers-${scope.from}-to-${scope.to}`}
              rows={researchers.rows}
              rowKey={(row) => row.person.key}
              empty="No researchers match these filters"
              columns={[
                ...personColumns(),
                {
                  header: "GPU-hours",
                  numeric: true,
                  value: (row) => oneDecimal(row.gpu_hours),
                },
                {
                  header: "Bookings",
                  numeric: true,
                  value: (row) => row.bookings,
                },
                {
                  header: "Fine-tune runs",
                  numeric: true,
                  value: (row) => row.finetune_runs,
                },
                {
                  header: "Succeeded",
                  numeric: true,
                  value: (row) => row.finetune_succeeded,
                },
                {
                  header: "Failed",
                  numeric: true,
                  value: (row) => row.finetune_failed,
                },
                {
                  header: "Datasets",
                  numeric: true,
                  value: (row) => row.datasets,
                },
                {
                  header: "Model requests",
                  numeric: true,
                  value: (row) => row.requests,
                },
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

export function AiTab({ scope }: { scope: Scope }) {
  const report = useQuery({
    ...aiQuery(scope),
    placeholderData: keepPreviousData,
  });
  return (
    <QueryStatus
      query={report}
      loading="Loading AI usage"
      failure="AI usage could not be loaded"
    >
      {(ai) => (
        <div className="flex flex-col gap-4">
          <InsightTable
            title="Requests by model"
            file={`insights-models-${scope.from}-to-${scope.to}`}
            rows={ai.models}
            rowKey={(row) => row.model}
            empty="No model requests in this period"
            columns={modelColumns(true)}
          />
          <Panel title="Peak hours">
            <PeakHours counts={ai.peak_hours} />
          </Panel>
          <InsightTable
            title="Chat attachments by type"
            file={`insights-attachments-${scope.from}-to-${scope.to}`}
            rows={ai.attachments}
            rowKey={(row) => row.kind}
            empty="Nobody attached a file to a chat in this period"
            columns={[
              { header: "Type", value: (row) => row.kind },
              {
                header: "Attachments",
                numeric: true,
                value: (row) => row.attachments,
              },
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
        <p role="alert" className="text-sm text-danger">
          Your choice could not be saved. Try again in a minute.
        </p>
      ) : null}
    </div>
  );
}

export function SummariesTab() {
  const report = useQuery(summariesQuery);
  return (
    <div className="flex flex-col gap-4">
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
            <div className="flex flex-col gap-4">
              <p className="text-sm text-muted">
                Each summary covers a complete week, Monday to Sunday on India
                time. This week so far is on the Overview tab; its summary is
                written next Monday.
              </p>
              {summaries.map((summary) => (
                <Panel
                  key={summary.week}
                  title={`Complete week: ${weekSpan(summary.week)}`}
                >
                  <p className="whitespace-pre-wrap text-sm text-text">
                    {summary.text}
                  </p>
                  <p className="mt-3 text-xs text-muted">
                    Written by {summary.model} from aggregated figures only; no
                    names, prompts or chat contents were sent to it.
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
