import { AreaChart, type ChartLayer, type ChartTone } from "../../ui/AreaChart";
import { EmptyState } from "../../ui/states";
import type { InsightsAi } from "./api";

const day = 24 * 60 * 60 * 1000;

export function instant(date: string): number {
  return new Date(`${date}T00:00:00+05:30`).getTime();
}

function dateLabel(at: number): string {
  return new Date(at).toLocaleDateString("en-IN", {
    timeZone: "Asia/Kolkata",
    day: "numeric",
    month: "short",
  });
}

export interface Line {
  name: string;
  tone: ChartTone;
  format: (value: number) => string;
  points: readonly { date: string; value: number }[];
}

export function DayChart({
  label,
  lines,
  empty,
}: {
  label: string;
  lines: readonly Line[];
  empty: string;
}) {
  const dates = lines.flatMap((line) => line.points.map((point) => point.date));
  const first = dates.reduce((low, date) => (date < low ? date : low), dates[0] ?? "");
  const last = dates.reduce((high, date) => (date > high ? date : high), first);
  if (
    first === "" ||
    lines.every((line) => line.points.every((point) => point.value === 0))
  ) {
    return <EmptyState title={empty} detail="The chart fills in once there is use to show." />;
  }
  const layers: ChartLayer[] = lines.map((line) => ({
    name: line.name,
    tone: line.tone,
    format: line.format,
    series: line.points.map((point) => [instant(point.date), point.value] as const),
  }));
  return (
    <AreaChart
      label={label}
      start={instant(first)}
      end={instant(last) + day - 1}
      formatTime={dateLabel}
      layers={layers}
    />
  );
}

const weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const hours = Array.from({ length: 24 }, (_, hour) => hour);
const shades = ["opacity-0", "opacity-20", "opacity-40", "opacity-60", "opacity-80", "opacity-100"];

export function PeakHours({ counts }: { counts: InsightsAi["peak_hours"] }) {
  if (counts.length === 0) {
    return (
      <EmptyState
        title="No model requests in this period"
        detail="The heatmap fills in once people use the models."
      />
    );
  }
  const busiest = Math.max(...counts.map((count) => count.requests));
  const requests = (weekday: number, hour: number) =>
    counts.find((count) => count.weekday === weekday && count.hour === hour)
      ?.requests ?? 0;
  return (
    <div className="overflow-x-auto">
      <table className="w-full border-separate border-spacing-0.5 text-xs">
        <caption className="sr-only">
          Model requests by weekday and hour, India time
        </caption>
        <thead>
          <tr>
            <th scope="col" className="w-10" />
            {hours.map((hour) => (
              <th key={hour} scope="col" className="font-mono font-normal text-muted">
                {String(hour).padStart(2, "0")}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {weekdays.map((name, index) => (
            <tr key={name}>
              <th scope="row" className="pr-2 text-left font-normal text-muted">
                {name}
              </th>
              {hours.map((hour) => {
                const value = requests(index + 1, hour);
                return (
                  <td
                    key={hour}
                    title={`${name} ${String(hour)}:00, ${String(value)} requests`}
                    className="relative h-6 min-w-6 rounded-sm bg-side text-center font-mono"
                  >
                    <span
                      aria-hidden="true"
                      className={`absolute inset-0 rounded-sm bg-brand ${shades[Math.ceil((5 * value) / busiest)] ?? "opacity-100"}`}
                    />
                    <span className="sr-only">{value}</span>
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
