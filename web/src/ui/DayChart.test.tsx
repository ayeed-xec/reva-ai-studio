import { render, screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { dateSteps, emptyRuns, labelEvery, monthSteps, wholeTicks } from './chartGeometry';
import { DayChart } from './DayChart';

const whole = (value: number) => String(value);

describe('day chart geometry', () => {
  it('picks_whole_number_ticks_that_cover_the_largest_value', () => {
    expect(wholeTicks(7)).toEqual({ top: 8, step: 2, values: [0, 2, 4, 6, 8] });
    expect(wholeTicks(3)).toEqual({ top: 3, step: 1, values: [0, 1, 2, 3] });
    expect(wholeTicks(0.4)).toEqual({ top: 1, step: 1, values: [0, 1] });
    expect(wholeTicks(0)).toEqual({ top: 1, step: 1, values: [0, 1] });
    expect(wholeTicks(12_345).values.every(Number.isInteger)).toBe(true);
  });

  it('lists_every_day_or_week_in_a_range', () => {
    expect(dateSteps('2026-12-30', '2027-01-02')).toEqual(['2026-12-30', '2026-12-31', '2027-01-01', '2027-01-02']);
    expect(dateSteps('2026-12-01', '2026-12-15', 7)).toEqual(['2026-12-01', '2026-12-08', '2026-12-15']);
    expect(dateSteps('2026-12-05', '2026-12-01')).toEqual([]);
  });

  it('lists_every_month_in_a_range_across_a_year_end', () => {
    expect(monthSteps('2026-11-17', '2027-01-01')).toEqual(['2026-11-01', '2026-12-01', '2027-01-01']);
    expect(monthSteps('2026-12-05', '2026-12-20')).toEqual(['2026-12-01']);
    expect(monthSteps('2026-12-05', '2026-12-01')).toEqual([]);
  });

  it('finds_runs_of_days_without_use', () => {
    expect(emptyRuns([3, 0, 0, 4, 0, 0, 0])).toEqual([
      [1, 2],
      [4, 6],
    ]);
    expect(emptyRuns([1, 0, 1], 2)).toEqual([]);
    expect(labelEvery(30)).toBe(5);
  });
});

describe('day chart', () => {
  it('draws_stacked_bars_with_a_legend_when_there_are_few_days', () => {
    const { container } = render(
      <DayChart
        label="Tokens each day"
        from="2026-12-01"
        to="2026-12-05"
        format={whole}
        stacked
        series={[
          { name: 'Input tokens', tone: 'info', points: [{ date: '2026-12-01', value: 3 }, { date: '2026-12-05', value: 2 }] },
          { name: 'Output tokens', tone: 'brand', points: [{ date: '2026-12-01', value: 4 }] },
        ]}
      />,
    );

    expect(screen.getByRole('img', { name: /Tokens each day\. Input tokens 5 in all\. Output tokens 4 in all\./ })).toBeInTheDocument();
    expect(container.querySelectorAll('rect[rx]')).toHaveLength(3);
    expect(container.querySelector('polyline')).toBeNull();
    const legend = screen.getByRole('list', { name: 'Tokens each day: legend' });
    expect(within(legend).getAllByRole('listitem').map((item) => item.textContent)).toEqual(['Input tokens', 'Output tokens']);
    expect(screen.getByText('No use on these days: 2 Dec to 4 Dec.')).toBeInTheDocument();
    expect(screen.getByText('8')).toBeInTheDocument();
    expect(screen.queryByText('7.5')).not.toBeInTheDocument();
  });

  it('draws_lines_over_a_long_range_and_names_the_quiet_days_instead_of_a_diagonal', () => {
    const { container } = render(
      <DayChart
        label="Active people"
        from="2026-11-01"
        to="2026-11-30"
        format={whole}
        series={[
          {
            name: 'Daily',
            tone: 'brand',
            points: [
              { date: '2026-11-01', value: 6 },
              { date: '2026-11-30', value: 2 },
            ],
          },
        ]}
      />,
    );

    expect(container.querySelectorAll('polyline')).toHaveLength(1);
    expect(screen.getByText('No use on these days: 2 Nov to 29 Nov.')).toBeInTheDocument();
    expect(screen.getByText('No use')).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Active people: legend' })).not.toBeInTheDocument();
  });
});
