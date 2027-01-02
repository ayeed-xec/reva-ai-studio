import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { buttonClass } from "../../ui/Button";
import { Field, Select, TextInput } from "../../ui/Field";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { SettingRow } from "../../ui/SettingRow";
import { EmptyState } from "../../ui/states";
import {
  type ClassAnalytics,
  type InsightsReportOptions,
  classAnalyticsQuery,
  count,
  mondayOf,
  orNoData,
  percentOf,
  reportAddress,
  reportOptionsQuery,
  setReportMail,
  weekSpan,
} from "./api";
import { AttendanceChart, WeekTable } from "./attendance";

const previewWeeks = 26;
const chartWeeks = 8;

function Head({ actions }: { actions?: ReactNode }) {
  return (
    <PageHead
      title="Weekly report"
      subtitle="Attendance, lab completion, grades, GPU minutes and AI use for each person."
      actions={actions}
    />
  );
}

function WeekFigures({ figures, week }: { figures: ClassAnalytics; week: string }) {
  const place = figures.weeks.indexOf(week);
  if (place < 0) {
    return (
      <p className="text-sm text-muted">
        {`Figures are shown here for the last ${String(previewWeeks)} weeks only. You can still download the report for this week.`}
      </p>
    );
  }
  const rows = figures.trend.filter((point) => point.week === week);
  const weeks = figures.weeks.slice(Math.max(0, place + 1 - chartWeeks), place + 1);
  const trend = figures.trend.filter((point) => weeks.includes(point.week));
  const [only] = rows;
  return (
    <>
      {only === undefined ? (
        <p className="text-sm text-muted">No lab sessions took place in this week.</p>
      ) : (
        <KpiRow>
          <Kpi label="Lab sessions" value={count(rows.reduce((total, row) => total + row.sessions, 0))} />
          {rows.length === 1 ? (
            <>
              <Kpi label="Attendance" value={orNoData(percentOf(only.attendance_rate))} detail={only.batch_name} />
              <Kpi label="Completion" value={orNoData(percentOf(only.completion_rate))} detail={only.batch_name} />
            </>
          ) : (
            <Kpi label="Batches with a lab" value={count(rows.length)} />
          )}
        </KpiRow>
      )}
      {trend.length === 0 ? null : (
        <Panel title="Attendance up to this week">
          <AttendanceChart trend={trend} weeks={weeks} />
        </Panel>
      )}
      {rows.length < 2 ? null : (
        <Panel title="Batches in this week" flush>
          <WeekTable caption="Batches in this week" rows={rows} />
        </Panel>
      )}
    </>
  );
}

function ReportMail({ options }: { options: InsightsReportOptions }) {
  const client = useQueryClient();
  const mail = useMutation({
    mutationFn: setReportMail,
    onSuccess: (_, subscribed) => {
      client.setQueryData(reportOptionsQuery.queryKey, { ...options, subscribed });
    },
  });
  return (
    <div className="rounded-lg bg-bg px-6 shadow-cell">
      <SettingRow title="Weekly email" detail="The report for the week before, every Monday.">
        <label className="flex items-center gap-2.5 text-sm text-text">
          <input
            type="checkbox"
            className="size-4 accent-action"
            checked={options.subscribed}
            disabled={mail.isPending}
            onChange={(event) => {
              mail.mutate(event.target.checked);
            }}
          />
          Email me the weekly report
        </label>
        {mail.isError ? (
          <p role="alert" className="text-sm text-err">
            Your choice could not be saved. Try again.
          </p>
        ) : null}
      </SettingRow>
    </div>
  );
}

function Report({ options }: { options: InsightsReportOptions }) {
  const [day, setDay] = useState(options.week);
  const [batch, setBatch] = useState("");
  const week = mondayOf(day === "" ? options.week : day);
  const figures = useQuery(classAnalyticsQuery(batch, previewWeeks));
  const scopes = [
    { value: "", label: options.whole_studio ? "The whole studio" : "All my batches" },
    ...options.batches.map((choice) => ({ value: choice.id, label: choice.name })),
  ];
  return (
    <>
      <Head
        actions={
          <>
            <a className={buttonClass("secondary")} href={reportAddress("pdf", week, batch)} download>
              Download PDF
            </a>
            <a className={buttonClass("primary")} href={reportAddress("xlsx", week, batch)} download>
              Download Excel
            </a>
          </>
        }
      />
      <div className="flex flex-wrap items-end justify-between gap-x-8 gap-y-4">
        <h2 className="text-lg font-medium tracking-tight text-ink">{weekSpan(week)}</h2>
        <div className="grid w-full gap-3 sm:w-auto sm:grid-cols-[12rem_16rem]">
          <Field label="Week starting">
            {(control) => (
              <TextInput
                {...control}
                type="date"
                value={day}
                onChange={(event) => {
                  setDay(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Batch">
            {(control) => (
              <Select
                {...control}
                options={scopes}
                value={batch}
                onChange={(event) => {
                  setBatch(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
      </div>
      <QueryStatus query={figures} loading="Loading the figures for this week" failure="The figures for this week could not be loaded">
        {(loaded) => <WeekFigures figures={loaded} week={week} />}
      </QueryStatus>
      <ReportMail options={options} />
    </>
  );
}

export default function WeeklyReportPage() {
  const options = useQuery(reportOptionsQuery);
  if (options.data !== undefined && (options.data.whole_studio || options.data.batches.length > 0)) {
    return <Report options={options.data} />;
  }
  return (
    <>
      <Head />
      <QueryStatus query={options} loading="Loading the report options" failure="The report options could not be loaded">
        {() => (
          <EmptyState
            title="You do not mentor any batch yet"
            detail="The weekly report covers the batches you mentor. Ask an administrator to add you to a batch."
          />
        )}
      </QueryStatus>
    </>
  );
}
