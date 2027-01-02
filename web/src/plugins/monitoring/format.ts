import { STUDIO_TIME_ZONE, formatClock } from '../../ui/formatDate';
export const noData = "No data";

export function reading(value: number | null, format: (value: number) => string) {
  return value === null ? noData : format(value);
}

export const gibibytes = (bytes: number) => `${(bytes / 1024 ** 3).toFixed(1)} GiB`;
export function share(used: number | null, total: number | null) {
  if (used === null || total === null) {
    return noData;
  }
  return `${(used / 1024 ** 3).toFixed(1)} of ${gibibytes(total)}`;
}

export function deviceTitle(device: { node: string; index: number; mig_instance: number | null }) {
  const gpu = `${device.node}, GPU ${String(device.index)}`;
  return device.mig_instance === null ? gpu : `${gpu}, MIG ${String(device.mig_instance)}`;
}

export const percent = (value: number) => `${value.toFixed(0)}%`;
export const celsius = (value: number) => `${value.toFixed(0)} °C`;
export const watts = (value: number) => `${value.toFixed(0)} W`;
export const seconds = (value: number) => `${value.toFixed(1)} s`;
export const requests = (value: number) => value.toFixed(0);
export const tokensPerSecond = (value: number) => `${value.toFixed(0)} tokens/s`;

const hourMinute: Intl.DateTimeFormatOptions = {
  timeZone: STUDIO_TIME_ZONE,
  hour: "2-digit",
  minute: "2-digit",
  hourCycle: "h23",
};

export function axisTime(longRange: boolean) {
  return (unixSeconds: number) =>
    new Date(unixSeconds * 1000).toLocaleString(
      "en-GB",
      longRange ? { weekday: "short", ...hourMinute } : hourMinute,
    );
}

export function clockTime(instant: string) {
  return formatClock(instant);
}
