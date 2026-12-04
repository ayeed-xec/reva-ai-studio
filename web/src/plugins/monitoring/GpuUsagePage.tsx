import { keepPreviousData, useMutation, useQuery } from "@tanstack/react-query";
import { useState } from "react";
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
    timeZone: "Asia/Kolkata",
    day: "numeric",
    month: "short",
  });
}

function lastUse(at: string): string {
  return new Date(at).toLocaleString("en-IN", {
    timeZone: "Asia/Kolkata",
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
  });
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
    ...gpuKinds,
    ...[...used]
      .filter((key) => !known.includes(key))
      .sort()
      .map((key) => ({ key, label: key })),
  ];
}

function PeopleTable({ rows }: { rows: readonly PersonGpuUse[] }) {
  if (rows.length === 0) {
    return (
      <EmptyState
        title="Nobody used a GPU in this period"
        detail="GPU bookings and class or aiDAPTIV fine-tuning runs appear here once they start."
      />
    );
  }
  const columns: Column<PersonGpuUse>[] = [
    {
      header: "Name",
      cell: (row) => (
        <Link to={`/admin/users?person=${row.user_id}`} className="text-action">
          {row.name}
        </Link>
      ),
    },
    { header: "Email", cell: (row) => row.email ?? "—" },
    {
      header: "Role",
      cell: (row) => row.role.charAt(0).toUpperCase() + row.role.slice(1),
    },
    { header: "Class or batch", cell: (row) => row.batches ?? "—" },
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
      cell: (row) => hours(row.total_gpu_hours),
    },
    {
      header: "Sessions or runs",
      numeric: true,
      cell: (row) => String(row.sessions),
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
  if (usage.series.every((point) => point.gpu_hours === 0)) {
    return (
      <EmptyState
        title="No GPU use in this period"
        detail="The chart fills in once someone uses a GPU."
      />
    );
  }
  return (
    <AreaChart
      label={`GPU-hours and people by ${usage.bucket}`}
      start={instant(usage.from)}
      end={instant(usage.to) + day - 1}
      formatTime={dateLabel}
      layers={[
        {
          name: "GPU-hours",
          tone: "brand",
          format: hours,
          series: usage.series.map(
            (point) => [instant(point.start), point.gpu_hours] as const,
          ),
        },
        {
          name: "People",
          tone: "info",
          format: (value) => value.toFixed(0),
          series: usage.series.map(
            (point) => [instant(point.start), point.people] as const,
          ),
        },
      ]}
    />
  );
}

function UnattributedPanel() {
  const board = useQuery(unattributedQuery);
  return (
    <Panel title="Cluster use not started by the studio">
      <QueryStatus
        query={board}
        loading="Loading cluster GPU use from Prometheus"
        failure="Cluster GPU use could not be loaded"
      >
        {(found) => (
          <div className="flex flex-col gap-3">
            <p className="text-sm text-muted">
              GPU memory each pod held over the last {String(found.window_days)}{" "}
              days, read from Prometheus. Not tied to a person, and only as far
              back as Prometheus keeps data. The studio&apos;s own model servers
              and jobs are left out.
            </p>
            <ProblemNotice problem={found.problem} />
            {found.pods.length === 0 ? (
              found.problem === null ? (
                <EmptyState
                  title="Nothing else held GPU memory"
                  detail="Every GPU in this window was used by the studio."
                />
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
        subtitle="Who used how many GPU-hours, from the studio's own booking and fine-tuning records. A session still running counts up to now. Days run on India time."
        actions={<ExportUsage period={period} />}
      />
      <div className="flex flex-col gap-4">
        <div className="flex flex-col gap-3 rounded-box border border-line bg-side p-3">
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
            <div className="grid grid-cols-[repeat(auto-fit,minmax(160px,1fr))] gap-3">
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
            <div className="flex flex-col gap-4">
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
          )}
        </QueryStatus>
        <UnattributedPanel />
      </div>
    </>
  );
}
