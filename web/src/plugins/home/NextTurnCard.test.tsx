import { render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { describe, expect, it } from 'vitest';
import { NextTurnView, countdown, phaseOf, turnTime, type NextTurn } from './NextTurnCard';

const now = Date.parse('2027-01-04T04:00:00Z');

function turn(change: Partial<NextTurn> = {}): NextTurn {
  return {
    state: 'planned',
    startsAt: '2027-01-04T05:15:00Z',
    endsAt: '2027-01-04T06:00:00Z',
    minutes: 45,
    reservationId: 'r1',
    labTitle: 'Fine-tune a small model',
    labId: 'lab-1',
    gpuId: 'lab-a',
    gpuGb: 6,
    shareId: 'lab-a-0',
    slot: 0,
    group: 2,
    noticeMinutes: 5,
    ...change,
  };
}

function show(value: NextTurn | null, at = now) {
  render(
    <MemoryRouter>
      <NextTurnView turn={value} now={at} />
    </MemoryRouter>,
  );
  return screen.getByRole('region', { name: 'Your next GPU turn' });
}

describe('next GPU turn card', () => {
  it('shows_a_coming_turn_with_time_countdown_and_lab_link', () => {
    const card = show(turn());
    expect(within(card).getByText('Coming up')).toBeInTheDocument();
    expect(within(card).getByText('Fine-tune a small model')).toBeInTheDocument();
    expect(within(card).getByText('Today 10:45–11:30 · 45 min')).toBeInTheDocument();
    expect(within(card).getByText('1:15:00')).toBeInTheDocument();
    expect(within(card).getByText(/Group 2/)).toBeInTheDocument();
    expect(within(card).getByRole('link', { name: 'Open my lab' })).toHaveAttribute('href', '/notebooks/lab-1');
  });

  it('says_starting_soon_inside_the_notice_minutes', () => {
    const card = show(turn(), Date.parse('2027-01-04T05:11:00Z'));
    expect(within(card).getByText('Starting soon')).toBeInTheDocument();
    expect(within(card).getByText('04:00')).toBeInTheDocument();
    expect(phaseOf(turn({ state: 'notified' }), now)).toBe('soon');
  });

  it('says_on_gpu_now_and_counts_to_the_end', () => {
    const card = show(turn({ state: 'active' }), Date.parse('2027-01-04T05:30:00Z'));
    expect(within(card).getByText('On GPU now')).toBeInTheDocument();
    expect(within(card).getByText(/Ends in/)).toBeInTheDocument();
    expect(within(card).getByText('30:00')).toBeInTheDocument();
  });

  it('says_missed_without_a_countdown', () => {
    const card = show(turn({ state: 'missed' }), Date.parse('2027-01-04T05:25:00Z'));
    expect(within(card).getByText('Missed')).toBeInTheDocument();
    expect(within(card).queryByText(/Starts in|Ends in/)).toBeNull();
    expect(within(card).getByText(/spare seat/)).toBeInTheDocument();
  });

  it('is_calm_when_no_turn_is_booked', () => {
    const card = show(null);
    expect(within(card).getByText(/No GPU turn booked/)).toBeInTheDocument();
    expect(within(card).queryByRole('link')).toBeNull();
  });

  it('announces_only_the_state_not_the_ticking_countdown', () => {
    const card = show(turn());
    const live = card.querySelectorAll('[aria-live]');
    expect(live).toHaveLength(1);
    expect(live[0]?.textContent).toBe('Coming up');
  });

  it('formats_other_days_and_long_waits', () => {
    expect(turnTime(turn({ startsAt: '2027-01-05T05:15:00Z', endsAt: '2027-01-05T06:00:00Z' }), now)).toBe(
      'Tomorrow 10:45–11:30',
    );
    expect(turnTime(turn({ startsAt: '2027-01-09T05:15:00Z', endsAt: '2027-01-09T06:00:00Z' }), now)).toBe(
      '9 Jan 2027, 10:45–11:30',
    );
    expect(countdown(2 * 24 * 3600 * 1000 + 3 * 3600 * 1000)).toBe('2 days 3 h');
  });
});
