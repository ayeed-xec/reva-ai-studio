import { QueryClientProvider } from '@tanstack/react-query';
import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { createStudioQueryClient } from '../../app/queryClient';
import { server } from '../../mocks/server';
import type { CardChoice } from './api';
import { CardBooking } from './CardBooking';

const sizes: CardChoice[] = [
  { size_gb: 24, greyed: true, answer: 'next_slot', starts_at: '2026-12-03T07:00:00Z', ends_at: '2026-12-03T09:00:00Z' },
  { size_gb: 48, greyed: false, answer: 'available', card: 'D' },
  { size_gb: 96, greyed: true, answer: 'unavailable' },
];

describe('booking a share of a GPU card', () => {
  it('greys out the sizes that cannot be honoured and offers the next feasible slot', async () => {
    server.use(http.get('/api/booking/cards/menu', () => HttpResponse.json({ sizes })));
    const client = createStudioQueryClient();
    const user = userEvent.setup();
    render(
      <QueryClientProvider client={client}>
        <CardBooking />
      </QueryClientProvider>,
    );

    await user.type(screen.getByLabelText('From'), '2026-12-03T10:00');
    await user.type(screen.getByLabelText('Until'), '2026-12-03T12:00');

    expect(await screen.findByRole('button', { name: '48 GB' })).toBeEnabled();
    expect(screen.getByRole('button', { name: '24 GB' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '96 GB' })).toBeDisabled();
    expect(screen.getByText(/Next feasible slot/)).toBeInTheDocument();
    expect(screen.getByText('Not available in the days open for booking')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Use that time' })).toBeEnabled();
  });

  it('says_how_to_see_sizes_and_limits_the_times_to_half_hours_from_thirty_minutes_ahead', () => {
    render(
      <QueryClientProvider client={createStudioQueryClient()}>
        <CardBooking />
      </QueryClientProvider>,
    );

    expect(screen.getByText('Choose From and Until to see which sizes are free then.')).toBeInTheDocument();
    const from = screen.getByLabelText('From');
    expect(from).toHaveAttribute('step', '1800');
    expect(new Date(from.getAttribute('min') ?? '').getTime()).toBeGreaterThan(Date.now() + 29 * 60 * 1000);
  });
});
