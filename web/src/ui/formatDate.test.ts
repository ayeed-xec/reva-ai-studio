import { describe, expect, it } from 'vitest';
import {
  STUDIO_TIME_ZONE,
  formatClock,
  formatDate,
  formatDateTime,
  fromStudioInput,
  studioDate,
  studioDayAfter,
  toStudioInput,
} from './formatDate';

describe('formatDate', () => {
  it('writes_a_day_in_india_time_with_a_short_month', () => {
    expect(formatDate('2026-12-05T04:00:00Z')).toBe('5 Dec 2026');
    expect(formatDate('2026-09-30T20:00:00Z')).toBe('1 Oct 2026');
  });

  it('adds_the_india_clock_time_in_24_hours', () => {
    expect(formatDateTime('2026-12-05T05:02:00Z')).toBe('5 Dec 2026, 10:32');
    expect(formatDateTime('2026-12-05T18:45:00Z')).toBe('6 Dec 2026, 00:15');
  });

  it('uses_the_one_studio_time_zone', () => {
    expect(STUDIO_TIME_ZONE).toBe('Asia/Kolkata');
    const at = '2026-12-05T18:45:00Z';
    const parts = new Intl.DateTimeFormat('en-GB', { timeZone: STUDIO_TIME_ZONE, day: 'numeric' }).format(new Date(at));
    expect(formatDate(at)).toBe(`${parts} Dec 2026`);
    expect(studioDate(at)).toBe('2026-12-06');
    expect(studioDayAfter('2026-12-31', 1)).toBe('2027-01-01');
  });

  it('reads_and_shows_typed_times_as_india_time', () => {
    expect(fromStudioInput('2027-01-10T14:27')).toBe('2027-01-10T08:57:00.000Z');
    expect(toStudioInput('2027-01-10T20:00:00Z')).toBe('2027-01-11T01:30');
    expect(formatClock('2027-01-10T18:30:00Z')).toBe('00:00');
  });
});
