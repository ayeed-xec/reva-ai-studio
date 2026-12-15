const minutesPerHour = 60;
const minutesPerDay = 24 * minutesPerHour;

function twoDigits(value: number) {
  return String(value).padStart(2, "0");
}

export function clockTime(minuteOfDay: number) {
  return `${twoDigits(Math.floor(minuteOfDay / minutesPerHour))}:${twoDigits(minuteOfDay % minutesPerHour)}`;
}

export function minuteOfDay(clock: string): number | undefined {
  const [hours, minutes] = clock.split(":").map(Number);
  if (
    hours === undefined ||
    minutes === undefined ||
    Number.isNaN(hours) ||
    Number.isNaN(minutes)
  ) {
    return undefined;
  }
  const minute = hours * minutesPerHour + minutes;
  return minute >= 0 && minute < minutesPerDay ? minute : undefined;
}

export function utcOffsetLabel(offsetMinutes: number) {
  const sign = offsetMinutes < 0 ? "-" : "+";
  return `UTC${sign}${clockTime(Math.abs(offsetMinutes))}`;
}

export function browserOffsetMinutes() {
  return 0 - new Date().getTimezoneOffset();
}
