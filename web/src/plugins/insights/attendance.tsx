import { dayName } from "../../ui/DayChart";
import { Table } from "../../ui/Table";
import { type ClassAnalytics, count, counted, percentOf } from "./api";
import { Reading } from "./charts";
import { Stacked } from "./Facts";
import { RateChart, type RateLine, mostRateLines } from "./RateChart";

type Point = ClassAnalytics["trend"][number];

const whole = (rate: number) => Math.round(rate * 100);

function change(now: number, before: number): string {
  const points = Math.abs(now - before);
  const unit = points === 1 ? "point" : "points";
  return now === before ? "the same as" : `${now > before ? "up" : "down"} ${String(points)} ${unit} from`;
}

export function attendanceReading(trend: readonly Point[]): string | null {
  const marked = trend.flatMap((point) =>
    point.attendance_rate === null ? [] : [{ ...point, percent: whole(point.attendance_rate) }],
  );
  const weeks = [...new Set(marked.map((point) => point.week))].sort();
  const latest = weeks.at(-1);
  if (latest === undefined) {
    return null;
  }
  const now = marked.filter((point) => point.week === latest).sort((left, right) => right.percent - left.percent);
  const best = now[0];
  const least = now.at(-1);
  if (best === undefined || least === undefined) {
    return null;
  }
  const when = `In the week of ${dayName(latest)}`;
  if (now.length > 1) {
    return best.percent === least.percent
      ? `${when}, attendance was ${String(best.percent)}% in each of ${count(now.length)} batches.`
      : `${when}, attendance was highest in ${best.batch_name} (${String(best.percent)}%) and lowest in ${least.batch_name} (${String(least.percent)}%).`;
  }
  const before = marked
    .filter((point) => point.batch_id === best.batch_id && point.week < latest)
    .sort((left, right) => right.week.localeCompare(left.week))[0];
  const start = `${when}, attendance in ${best.batch_name} was ${String(best.percent)}%`;
  return before === undefined
    ? `${start}.`
    : `${start}, ${change(best.percent, before.percent)} the week of ${dayName(before.week)}.`;
}

function linesOf(trend: readonly Point[]): RateLine[] {
  const batches = new Map<string, { name: string; sessions: number; points: RateLine["points"][number][] }>();
  for (const point of trend) {
    const batch = batches.get(point.batch_id) ?? { name: point.batch_name, sessions: 0, points: [] };
    batch.sessions += point.sessions;
    batch.points.push({
      week: point.week,
      percent: point.attendance_rate === null ? null : whole(point.attendance_rate),
    });
    batches.set(point.batch_id, batch);
  }
  return [...batches.values()].sort((left, right) => right.sessions - left.sessions);
}

export function AttendanceChart({ trend, weeks }: { trend: readonly Point[]; weeks: readonly string[] }) {
  const lines = linesOf(trend);
  const reading = attendanceReading(trend);
  return (
    <>
      {reading === null ? null : <Reading>{reading}</Reading>}
      <RateChart
        label="Attendance rate by week"
        weeks={weeks}
        lines={lines}
        empty={trend.length === 0 ? "No lab sessions in these weeks" : "No attendance is marked in these weeks"}
      />
      {lines.length > mostRateLines ? (
        <p className="mt-3 text-sm text-muted">
          {`The chart shows the ${String(mostRateLines)} batches with the most sessions. The table has all ${count(lines.length)}.`}
        </p>
      ) : null}
    </>
  );
}

export function WeekTable({ caption, rows, week }: { caption: string; rows: readonly Point[]; week?: (row: Point) => string }) {
  return (
    <Table
      caption={caption}
      columns={[
        ...(week === undefined ? [] : [{ header: "Week", cell: week }]),
        { header: "Batch", cell: (row: Point) => <Stacked main={row.batch_name} under={counted(row.sessions, "session", "sessions")} /> },
        { header: "Attendance", cell: (row: Point) => percentOf(row.attendance_rate), numeric: true },
        { header: "Completion", cell: (row: Point) => percentOf(row.completion_rate), numeric: true },
      ]}
      rows={rows}
      rowKey={(row) => `${row.week}-${row.batch_id}`}
    />
  );
}
