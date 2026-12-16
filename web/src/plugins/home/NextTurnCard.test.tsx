import { render, screen, within } from '@testing-library/react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { STUDIO_TIME_ZONE, clearZoneLabel } from '../../ui/formatDate';
import { NextTurnView, countdown, phaseOf, seatLabel, turnTime, type NextTurn } from './NextTurnCard';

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
    slots: 1,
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

let browserZone = STUDIO_TIME_ZONE;
const resolved = Intl.DateTimeFormat.prototype.resolvedOptions.bind(new Intl.DateTimeFormat());

function browserIn(zone: string) {
  browserZone = zone;
}

describe('next GPU turn card', () => {
  beforeEach(() => {
    browserIn(STUDIO_TIME_ZONE);
    vi.spyOn(Intl.DateTimeFormat.prototype, 'resolvedOptions').mockImplementation(() => ({
      ...resolved(),
      timeZone: browserZone,
    }));
  });

  afterEach(() => {
    vi.restoreAllMocks();
  });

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

  it('calls_a_turn_just_after_midnight_tomorrow_by_calendar_date', () => {
    const lateEvening = Date.parse('2027-01-04T17:30:00Z');
    const early = turn({ startsAt: '2027-01-04T18:45:00Z', endsAt: '2027-01-04T19:30:00Z' });
    expect(turnTime(early, lateEvening)).toBe('Tomorrow 00:15–01:00');
    const dayAfter = turn({ startsAt: '2027-01-05T19:00:00Z', endsAt: '2027-01-05T19:45:00Z' });
    expect(turnTime(dayAfter, lateEvening)).toBe('6 Jan 2027, 00:30–01:15');
  });

  it('labels_the_studio_zone_when_the_browser_is_elsewhere', () => {
    browserIn('Europe/London');
    expect(turnTime(turn(), now)).toBe('Today 10:45–11:30 IST');
    const card = show(turn());
    expect(within(card).getByText('Today 10:45–11:30 IST · 45 min')).toBeInTheDocument();
    expect(turnTime(turn(), now, 'Asia/Calcutta')).toBe('Today 10:45–11:30');
  });

  it('shows_one_two_and_four_slot_seats', () => {
    expect(seatLabel(turn())).toBe('Group 2 · GPU lab-a · share lab-a-0 · seat 1 (6 GB)');
    expect(seatLabel(turn({ slots: 2, gpuGb: 12, slot: 2, group: null }))).toBe(
      'GPU lab-a · share lab-a-0 · seats 3–4 (12 GB)',
    );
    expect(seatLabel(turn({ slots: 4, gpuGb: 24, group: null }))).toBe('GPU lab-a · share lab-a-0 · whole share (24 GB)');
    const card = show(turn({ slots: 2, gpuGb: 12 }));
    expect(within(card).getByText(/seats 1–2 \(12 GB\)/)).toBeInTheDocument();
  });
  it('decides_the_zone_label_by_the_offset_at_the_turns_own_start', () => {
    const now2005 = Date.parse('2005-06-01T04:00:00Z');
    const old = turn({ startsAt: '2005-06-01T05:15:00Z', endsAt: '2005-06-01T06:00:00Z' });
    expect(turnTime(old, now2005, 'Asia/Colombo')).toMatch(/^Today 10:45–11:30 \S/);
    expect(turnTime(turn(), now, 'Asia/Colombo')).toBe('Today 10:45–11:30');
  });

  it('keeps_a_clear_label_when_the_runtime_names_the_zone_by_offset', () => {
    expect(clearZoneLabel('IST')).toBe('IST');
    expect(clearZoneLabel('GMT+5:30')).toBe('Kolkata time (GMT+5:30)');
    expect(clearZoneLabel(undefined)).toBe('Kolkata time');
  });
});
