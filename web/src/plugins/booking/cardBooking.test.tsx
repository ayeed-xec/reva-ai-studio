import { QueryClientProvider } from '@tanstack/react-query';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { createStudioQueryClient } from '../../app/queryClient';
import { failApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import type { CardChoice, CardHold } from './api';
import { CardBooking } from './CardBooking';
import { CardHolds, holdSummary } from './CardHolds';

const menuPath = '/api/booking/cards/menu';
const holdsPath = '/api/booking/cards/holds';

const sizes: CardChoice[] = [
  { size_gb: 24, greyed: true, answer: 'next_slot', starts_at: '2026-12-03T07:00:00Z', ends_at: '2026-12-03T09:00:00Z' },
  { size_gb: 48, greyed: false, answer: 'available', card: 'D' },
  { size_gb: 96, greyed: true, answer: 'unavailable' },
];

const hold: CardHold = {
  id: '0195a3c2-0000-7000-8000-0000000000c1',
  card: 'D',
  size_gb: 48,
  lab: false,
  starts_at: '2099-12-03T07:00:00Z',
  ends_at: '2099-12-03T09:00:00Z',
  failure: null,
};

function show() {
  const client = createStudioQueryClient();
  client.setDefaultOptions({ queries: { retry: false } });
  render(
    <QueryClientProvider client={client}>
      <CardHolds />
      <CardBooking />
    </QueryClientProvider>,
  );
  return userEvent.setup();
}

describe('booking a share of a GPU card', () => {
  it('greys_out_the_sizes_that_cannot_be_honoured_and_offers_the_next_free_time', async () => {
    server.use(serveApi(menuPath, { sizes }), serveApi(holdsPath, []));
    const user = show();

    expect(await screen.findByRole('button', { name: '48 GB' })).toBeEnabled();
    expect(screen.getByRole('button', { name: '24 GB' })).toBeDisabled();
    expect(screen.getByRole('button', { name: '96 GB' })).toBeDisabled();
    expect(screen.getByText('Next free Thu 3 Dec, 12:30')).toBeInTheDocument();
    expect(screen.getByText('Not available in the days open for booking')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Use that time' }));
    expect(screen.getByLabelText('From')).toHaveValue('2026-12-03T12:30');
    expect(screen.getByLabelText('Until')).toHaveValue('2026-12-03T14:30');
  });

  it('starts_from_a_time_at_least_half_an_hour_ahead_and_explains_a_wrong_end', async () => {
    server.use(serveApi(menuPath, { sizes }), serveApi(holdsPath, []));
    show();

    const from = await screen.findByLabelText('From');
    expect(from).toHaveAttribute('step', '1800');
    const start = (from as HTMLInputElement).value;
    expect(Date.parse(`${start}+05:30`)).toBeGreaterThan(Date.now() + 29 * 60 * 1000);

    fireEvent.change(screen.getByLabelText('Until'), { target: { value: start } });
    expect(screen.getByText('Until must be later than From.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Book' })).toBeDisabled();
  });

  it('is_not_offered_when_no_cards_are_lent', async () => {
    let asked = false;
    server.use(
      serveApi(holdsPath, []),
      http.get(`*${menuPath}`, () => {
        asked = true;
        return HttpResponse.json({ code: 'cards_not_lent', message: 'No cards are lent.' }, { status: 404 });
      }),
    );
    show();

    await waitFor(() => {
      expect(asked).toBe(true);
    });
    expect(screen.queryByRole('heading', { name: 'Book a share of a GPU card' })).toBeNull();
  });
});

describe('my GPU card bookings', () => {
  it('lists_a_booking_and_cancels_it_after_asking', async () => {
    let released = '';
    server.use(
      serveApi(menuPath, { sizes }),
      serveApi(holdsPath, [hold]),
      http.post(`*${holdsPath}/:id/release`, ({ params }) => {
        released = String(params.id);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const user = show();

    expect(await screen.findByText(/You do not need to check in/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: `Cancel: ${holdSummary(hold)}` }));
    expect(released).toBe('');
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Cancel the booking' }));
    await waitFor(() => {
      expect(released).toBe(hold.id);
    });
  });

  it('says_why_a_booking_failed_and_offers_no_cancel', async () => {
    server.use(serveApi(menuPath, { sizes }), serveApi(holdsPath, [{ ...hold, failure: 'The card could not be prepared.' }]));
    show();

    expect(await screen.findByText('The card could not be prepared.')).toBeInTheDocument();
    expect(screen.getByText('Failed')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Cancel/ })).toBeNull();
  });

  it('says_when_the_list_cannot_be_loaded', async () => {
    server.use(serveApi(menuPath, { sizes }), failApi(holdsPath, 503, 'The booking records could not be read.'));
    show();

    expect(await screen.findByRole('alert')).toHaveTextContent('The booking records could not be read.');
  });
});
