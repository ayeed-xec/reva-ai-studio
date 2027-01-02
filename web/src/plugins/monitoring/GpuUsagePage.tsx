import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { Link } from "react-router";
import { QueryStatus } from "../../shell/QueryStatus";
import { AreaChart } from "../../ui/AreaChart";
import { Button } from "../../ui/Button";
import { Field, TextInput } from "../../ui/Field";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { Segmented } from "../../ui/Segmented";
import { Table, type Column } from "../../ui/Table";
import { EmptyState } from "../../ui/states";
import { useToasts } from "../../ui/toasts";
import { ProblemNotice } from "./ProblemNotice";
import {
  dayOffset,
  exportUsage,
  gpuKinds,
  hours,
  termStart,
  unattributedQuery,
  usageQuery,
  type GpuUsageReport,
  type PersonGpuUse,
  type UsageBucket,
  type UsagePeriod,
} from "./usageApi";
import { STUDIO_TIME_ZONE, formatDateTime } from '../../ui/formatDate';

type RangeChoice = "7" | "30" | "term" | "custom";

const ranges: readonly { value: RangeChoice; label: string }[] = [
  { value: "7", label: "7 days" },
  { value: "30", label: "30 days" },
  { value: "term", label: "This term" },
  { value: "custom", label: "Custom" },
];

const buckets: readonly { value: UsageBucket; label: string }[] = [
  { value: "day", label: "By day" },
  { value: "week", label: "By week" },
];

const day = 24 * 60 * 60 * 1000;

function instant(date: string): number {
  return new Date(`${date}T00:00:00+05:30`).getTime();
}

function dateLabel(at: number): string {
  return new Date(at).toLocaleDateString("en-IN", {
    timeZone: STUDIO_TIME_ZONE,
    day: "numeric",
    month: "short",
  });
}

function lastUse(at: string): string {
  return formatDateTime(at);
}

function periodOf(
  range: RangeChoice,
  custom: { from: string; to: string },
  bucket: UsageBucket,
): UsagePeriod {
  const today = dayOffset(0);
  if (range === "custom") {
    return { ...custom, bucket };
  }
  const from =
    range === "term" ? termStart(today) : dayOffset(1 - Number(range));
  return { from, to: today, bucket };
}

function saveFile(document: string, name: string) {
  const address = URL.createObjectURL(
    new Blob([document], { type: "text/csv" }),
  );
  const link = window.document.createElement("a");
  link.href = address;
  link.download = name;
  link.click();
  URL.revokeObjectURL(address);
}

function ExportUsage({ period }: { period: UsagePeriod }) {
  const show = useToasts((state) => state.show);
  const name = `gpu-usage-${period.from}-to-${period.to}.csv`;
  const exporting = useMutation({
    mutationFn: () => exportUsage(period),
    onSuccess: (document) => {
      saveFile(document, name);
      show(`Saved ${name} with one row per person.`, "ok");
    },
    onError: (error) => {
      show(error.message, "err");
    },
  });
  return (
    <Button
      variant="primary"
      disabled={exporting.isPending}
      onClick={() => {
        exporting.mutate();
      }}
    >
      {exporting.isPending ? "Exporting" : "Export CSV"}
    </Button>
  );
}

function kindsIn(rows: readonly PersonGpuUse[]) {
  const used = new Set(rows.flatMap((row) => Object.keys(row.gpu_hours)));
  const known = gpuKinds.map((kind) => kind.key);
  return [
    ...gpuKinds.filter((kind) => used.has(kind.key)),
    ...[...used]
      .filter((key) => !known.includes(key))
      .sort()
      .map((key) => ({ key, label: key })),
  ];
}

function Stacked({ main, under }: { main: ReactNode; under: string | null }) {
  return (
    <span className="flex flex-col gap-0.5">
      <span>{main}</span>
      {under === null ? null : <span className="font-sans text-xs text-muted">{under}</span>}
    </span>
  );
}

function PeopleTable({ rows }: { rows: readonly PersonGpuUse[] }) {
  if (rows.length === 0) {
    return (
      <p className="px-6 pb-4 text-sm text-muted">Nobody used a GPU in this period.</p>
    );
  }
  const columns: Column<PersonGpuUse>[] = [
    {
      header: "Person",
      cell: (row) => (
        <Stacked
          main={
            <Link to={`/admin/users?person=${row.user_id}`} className="font-medium text-action">
              {row.name}
            </Link>
          }
          under={row.email}
        />
      ),
    },
    {
      header: "Role",
      cell: (row) => <Stacked main={row.role.charAt(0).toUpperCase() + row.role.slice(1)} under={row.batches} />,
    },
    ...kindsIn(rows).map((kind) => ({
      header: `${kind.label} (GPU-h)`,
      numeric: true,
      cell: (row: PersonGpuUse) => {
        const used = row.gpu_hours[kind.key];
        return used === undefined ? "—" : hours(used);
      },
    })),
    {
      header: "Total (GPU-h)",
      numeric: true,
      cell: (row) => (
        <Stacked
          main={<span className="font-medium text-ink">{hours(row.total_gpu_hours)}</span>}
          under={`${String(row.sessions)} ${row.sessions === 1 ? "session or run" : "sessions or runs"}`}
        />
      ),
    },
    { header: "Last use", cell: (row) => lastUse(row.last_used_at) },
  ];
  return (
    <Table
      caption="GPU-hours by person"
      rows={rows}
      rowKey={(row) => row.user_id}
      columns={columns}
    />
  );
}

function UsageChart({ usage }: { usage: GpuUsageReport }) {
  const [first, ...rest] = usage.series;
  if (first === undefined) {
    return null;
  }
  const top = rest.reduce((best, point) => (point.gpu_hours > best.gpu_hours ? point : best), first);
  return (
    <figure className="flex flex-col gap-4">
      <p className="max-w-[90ch] text-base text-text">
        {`GPU use was highest ${usage.bucket === "week" ? "in the week of" : "on"} ${dateLabel(instant(top.start))}: ${hours(top.gpu_hours)} GPU-hours by ${String(top.people)} ${top.people === 1 ? "person" : "people"}.`}
      </p>
      <div className="text-brand">
        <AreaChart
          label={`GPU-hours and people by ${usage.bucket}`}
          start={instant(usage.from)}
          end={instant(usage.to) + day - 1}
          formatTime={dateLabel}
          layers={[
            {
              name: "People",
              tone: "info",
              format: (value) => value.toFixed(0),
              series: usage.series.map(
                (point) => [instant(point.start), point.people] as const,
              ),
            },
            {
              name: "GPU-hours",
              tone: "brand",
              format: hours,
              series: usage.series.map(
                (point) => [instant(point.start), point.gpu_hours] as const,
              ),
            },
          ]}
        />
      </div>
      <figcaption>
        <ul aria-label="Chart legend" className="flex flex-wrap gap-x-5 gap-y-1 text-sm text-text">
          <li className="flex items-center gap-1.5">
            <span aria-hidden="true" className="size-3 rounded-sm bg-brand" />
            GPU-hours, left scale
          </li>
          <li className="flex items-center gap-1.5">
            <span aria-hidden="true" className="size-3 rounded-sm bg-info" />
            People, right scale
          </li>
        </ul>
      </figcaption>
    </figure>
  );
}

function UnattributedPanel() {
  const board = useQuery(unattributedQuery);
  return (
    <Panel title="Cluster use not started by the studio" flush>
      <QueryStatus
        query={board}
        loading="Loading cluster GPU use from Prometheus"
        failure="Cluster GPU use could not be loaded"
      >
        {(found) => (
          <div className="flex flex-col gap-3">
            <div className="flex flex-col gap-3 px-6">
              <p className="max-w-[80ch] text-sm text-muted">
                GPU memory held by other pods over the last {String(found.window_days)} days. It is not tied to a person,
                and goes back only as far as Prometheus keeps data.
              </p>
              <ProblemNotice problem={found.problem} />
            </div>
            {found.pods.length === 0 ? (
              found.problem === null ? (
                <p className="px-6 pb-4 text-sm text-text">Nothing outside the studio held GPU memory.</p>
              ) : null
            ) : (
              <Table
                caption="GPU memory-hours by pod, not started by the studio"
                rows={found.pods}
                rowKey={(pod) => `${pod.namespace}/${pod.pod}`}
                columns={[
                  { header: "Namespace", cell: (pod) => pod.namespace },
                  { header: "Pod", cell: (pod) => pod.pod },
                  {
                    header: "GPU memory (GiB-hours)",
                    numeric: true,
                    cell: (pod) =>
                      (pod.memory_byte_hours / 1024 ** 3).toFixed(1),
                  },
                ]}
              />
            )}
          </div>
        )}
      </QueryStatus>
    </Panel>
  );
}

export default function GpuUsagePage() {
  const [range, setRange] = useState<RangeChoice>("30");
  const [custom, setCustom] = useState({
    from: dayOffset(-29),
    to: dayOffset(0),
  });
  const [bucket, setBucket] = useState<UsageBucket>("day");
  const period = periodOf(range, custom, bucket);
  const report = useQuery({
    ...usageQuery(period),
    placeholderData: keepPreviousData,
  });
  return (
    <>
      <PageHead
        title="GPU usage by person"
        subtitle="From the studio's booking and fine-tuning records. A running session counts up to now. Days are in India time."
        actions={<ExportUsage period={period} />}
      />
      <div className="flex flex-col gap-6">
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center gap-3">
            <Segmented
              label="Period"
              options={ranges}
              value={range}
              onChange={setRange}
            />
            <Segmented
              label="Group the chart"
              options={buckets}
              value={bucket}
              onChange={setBucket}
            />
          </div>
          {range === "custom" ? (
            <div className="grid gap-3 sm:grid-cols-[12rem_12rem]">
              <Field label="From">
                {(control) => (
                  <TextInput
                    {...control}
                    type="date"
                    value={custom.from}
                    max={custom.to}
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
                    min={custom.from}
                    onChange={(event) => {
                      setCustom({ ...custom, to: event.target.value });
                    }}
                  />
                )}
              </Field>
            </div>
          ) : null}
        </div>
        <QueryStatus
          query={report}
          loading="Loading GPU usage"
          failure="GPU usage could not be loaded"
        >
          {(usage) => (
            usage.rows.length === 0 && usage.series.every((point) => point.gpu_hours === 0) ? (
              <EmptyState
                title="No GPU use in this period"
                detail="GPU bookings and class or aiDAPTIV fine-tuning runs appear here once they start."
              />
            ) : (
              <div className="flex flex-col gap-6">
                <KpiRow>
                  <Kpi
                    label="People who used a GPU"
                    value={String(usage.people)}
                  />
                  <Kpi label="GPU-hours" value={hours(usage.gpu_hours)} />
                  <Kpi label="Sessions or runs" value={String(usage.sessions)} />
                </KpiRow>
                <Panel title="GPU-hours and people over time">
                  <UsageChart usage={usage} />
                </Panel>
                <Panel title="By person" flush>
                  <PeopleTable rows={usage.rows} />
                </Panel>
              </div>
            )
          )}
        </QueryStatus>
        <UnattributedPanel />
      </div>
    </>
  );
}
