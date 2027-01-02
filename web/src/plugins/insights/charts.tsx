import type { ChartTone } from "../../ui/AreaChart";
import { DayChart as DaysChart } from "../../ui/DayChart";
import { type InsightsAi, counted } from "./api";

export function Reading({ children }: { children: string }) {
  return <p className="mb-5 max-w-[90ch] text-base text-text">{children}</p>;
}

function NothingYet({ children }: { children: string }) {
  return <p className="text-sm text-muted">{children}</p>;
}

export interface Line {
  name: string;
  tone: ChartTone;
  points: readonly { date: string; value: number }[];
}

export function DayChart({
  label,
  lines,
  empty,
  format,
  every = "day",
}: {
  label: string;
  lines: readonly Line[];
  empty: string;
  format: (value: number) => string;
  every?: "day" | "week";
}) {
  const dates = lines.flatMap((line) => line.points.map((point) => point.date));
  const first = dates.reduce((low, date) => (date < low ? date : low), dates[0] ?? "");
  const last = dates.reduce((high, date) => (date > high ? date : high), first);
  if (
    first === "" ||
    lines.every((line) => line.points.every((point) => point.value === 0))
  ) {
    return <NothingYet>{`${empty}.`}</NothingYet>;
  }
  return (
    <DaysChart
      label={label}
      from={first}
      to={last}
      format={format}
      every={every}
      series={lines.map((line) => ({ name: line.name, tone: line.tone, points: line.points }))}
    />
  );
}

const weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const hours = Array.from({ length: 24 }, (_, hour) => hour);
const shades = ["opacity-0", "opacity-20", "opacity-40", "opacity-60", "opacity-80", "opacity-100"];

export function PeakHours({ counts }: { counts: InsightsAi["peak_hours"] }) {
  if (counts.length === 0) {
    return <NothingYet>No model requests in this period.</NothingYet>;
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
                    title={`${name} ${String(hour)}:00, ${String(value)} ${value === 1 ? "request" : "requests"}`}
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

const longWeekdays = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];

export function peakReading(counts: InsightsAi["peak_hours"]): string | null {
  const [first, ...rest] = counts;
  if (first === undefined) {
    return null;
  }
  const top = rest.reduce((best, count) => (count.requests > best.requests ? count : best), first);
  const day = longWeekdays[top.weekday - 1] ?? "";
  return `The busiest hour is ${day} from ${String(top.hour).padStart(2, "0")}:00, with ${counted(top.requests, "request", "requests")}.`;
}
