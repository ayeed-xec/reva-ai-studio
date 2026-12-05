import { describe, expect, it } from 'vitest';
import { formatDate, formatDateTime } from './formatDate';

describe('formatDate', () => {
  it('writes_a_day_in_india_time_with_a_short_month', () => {
    expect(formatDate('2026-12-05T04:00:00Z')).toBe('5 Dec 2026');
    expect(formatDate('2026-09-30T20:00:00Z')).toBe('1 Oct 2026');
  });

  it('adds_the_india_clock_time_in_24_hours', () => {
    expect(formatDateTime('2026-12-05T05:02:00Z')).toBe('5 Dec 2026, 10:32');
    expect(formatDateTime('2026-12-05T18:45:00Z')).toBe('6 Dec 2026, 00:15');
  });
});
