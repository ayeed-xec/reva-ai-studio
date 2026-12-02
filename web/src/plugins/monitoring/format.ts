export const noData = "No data";

export function reading(value: number | null, format: (value: number) => string) {
  return value === null ? noData : format(value);
}

export const gibibytes = (bytes: number) => `${(bytes / 1024 ** 3).toFixed(1)} GiB`;
export const percent = (value: number) => `${value.toFixed(0)}%`;
export const celsius = (value: number) => `${value.toFixed(0)} °C`;
export const watts = (value: number) => `${value.toFixed(0)} W`;
export const seconds = (value: number) => `${value.toFixed(1)} s`;
export const requests = (value: number) => value.toFixed(0);

export function clockTime(instant: string) {
  return new Date(instant).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
}
