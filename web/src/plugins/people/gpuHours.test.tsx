import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins as livePlugins } from '..';
import { retiredPeoplePlugin } from './retired';

const plugins = [...livePlugins, retiredPeoplePlugin];
import type { ComputeRequest, MyGrants } from './api';

const ID = '0190d1a0-0000-7000-8000-0000000000c1';

const request: ComputeRequest = {
  id: ID,
  student_id: '0190d1a0-0000-7000-8000-0000000000d1',
  student_name: 'Diya Patel',
  batch: 'Year 3 Batch 1',
  needs_support: true,
  hours: 5,
  slice_gb: 24,
  reason: 'Fine-tune my model for the project',
  status: 'pending',
  requested_at: '2027-01-04T09:00:00Z',
  endorsed_by: null,
  endorsed_at: null,
  granted_hours: null,
  expires_at: null,
  decided_at: null,
  decision_note: null,
};

const none: MyGrants = {
  balance: { granted_minutes: 0, used_minutes: 0, remaining_minutes: 0, next_expiry: null },
  requests: [],
};

const studentNav: ShellNav = {
  person: { display_name: 'Diya Patel', roles: ['Student'] },
  sections: [{ title: 'Compute', entries: [{ plugin: 'people', path: '/gpu-hours', label: 'Request GPU hours' }] }],
};
const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [{ title: 'Teaching', entries: [{ plugin: 'people', path: '/endorse-hours', label: 'Endorse GPU hours' }] }],
};
const adminNav: ShellNav = {
  person: { display_name: 'Lakshmi Anand', roles: ['Admin'] },
  sections: [{ title: 'Administration', entries: [{ plugin: 'people', path: '/admin/requests', label: 'Requests' }] }],
};

describe('request GPU hours (student)', () => {
  it('shows_the_balance_and_the_status_of_each_request', async () => {
    server.use(
      serveApi('/api/people/grants/mine', {
        balance: { granted_minutes: 300, used_minutes: 90, remaining_minutes: 210, next_expiry: '2027-03-01T18:29:00Z' },
        requests: [
          { ...request, status: 'approved', granted_hours: 5, expires_at: '2027-03-01T18:29:00Z' },
          { ...request, id: 'older', status: 'declined', decision_note: 'Use the lab hours first' },
        ],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/gpu-hours' });

    expect(await screen.findByText('3 h 30 min left')).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Book a GPU' })).not.toBeInTheDocument();
    const table = screen.getByRole('table', { name: 'Your requests for GPU hours' });
    expect(within(table).getByText('Approved')).toBeInTheDocument();
    expect(table).toHaveTextContent('5 hours granted, to use before');
    expect(within(table).getByText('Declined')).toBeInTheDocument();
    expect(table).toHaveTextContent('Use the lab hours first');
  });

  it('says_what_to_do_when_there_are_no_hours_and_no_requests', async () => {
    server.use(serveApi('/api/people/grants/mine', none));
    renderStudio({ plugins, nav: studentNav, path: '/gpu-hours' });

    expect(await screen.findByText('No hours left')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'You have not asked for hours yet' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Send request' })).toBeInTheDocument();
  });

  it('sends_the_request_with_the_defaults_and_the_reason', async () => {
    const sent: unknown[] = [];
    server.use(
      serveApi('/api/people/grants/mine', none),
      http.post('*/api/people/grants/requests', async ({ request: incoming }) => {
        sent.push(await incoming.json());
        return HttpResponse.json(request, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/gpu-hours' });

    await user.type(await screen.findByLabelText('What are the hours for?'), 'Fine-tune my model');
    await user.click(screen.getByRole('button', { name: 'Send request' }));

    expect(await screen.findByText('Request sent. Your teacher and the AI Lab administrators will decide.')).toBeInTheDocument();
    expect(sent).toEqual([{ hours: 5, slice_gb: 24, reason: 'Fine-tune my model' }]);
  });

  it('offers_only_the_gpu_shares_that_can_be_booked', async () => {
    server.use(serveApi('/api/people/grants/mine', none), serveApi('/api/booking/sizes', { sizes_gb: [24] }));
    renderStudio({ plugins, nav: studentNav, path: '/gpu-hours' });

    await screen.findByLabelText('What are the hours for?');
    const share = await screen.findByRole('combobox', { name: 'Which GPU share?' });
    await waitFor(() => {
      expect(within(share).getAllByRole('option').map((option) => option.textContent)).toEqual([
        'Standard (24 GB): fine for most projects',
      ]);
    });
  });

  it('shows_the_refusal_in_one_sentence', async () => {
    server.use(
      serveApi('/api/people/grants/mine', none),
      failApi('/api/people/grants/requests', 409, 'You already have a request waiting for an answer.', 'post'),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/gpu-hours' });

    await user.type(await screen.findByLabelText('What are the hours for?'), 'Project');
    await user.click(screen.getByRole('button', { name: 'Send request' }));

    expect(await screen.findByText('You already have a request waiting for an answer.')).toBeInTheDocument();
  });

  it('replaces_the_form_with_the_waiting_status_while_a_request_is_open', async () => {
    server.use(serveApi('/api/people/grants/mine', { ...none, requests: [request] }));
    renderStudio({ plugins, nav: studentNav, path: '/gpu-hours' });

    expect(await screen.findByText(/Your request for 5 hours is waiting for an answer/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Send request' })).not.toBeInTheDocument();
  });
});

describe('endorse GPU hours (faculty)', () => {
  it('lists_the_students_of_the_class_and_endorses_one', async () => {
    let endorsed = false;
    server.use(
      http.get('*/api/people/grants/endorsements', () =>
        HttpResponse.json({ requests: [endorsed ? { ...request, status: 'endorsed' } : request] }),
      ),
      http.post(`*/api/people/grants/requests/${ID}/endorse`, () => {
        endorsed = true;
        return HttpResponse.json({ ...request, status: 'endorsed' });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: '/endorse-hours' });

    const table = await screen.findByRole('table', { name: 'Requests for GPU hours from your students' });
    expect(table).toHaveTextContent('Diya Patel');
    expect(table).toHaveTextContent('Year 3 Batch 1');
    await user.click(within(table).getByRole('button', { name: "Support Diya Patel's request" }));

    expect(await screen.findByText('You support this')).toBeInTheDocument();
  });

  it('says_when_nothing_is_waiting_and_offers_the_classes', async () => {
    server.use(serveApi('/api/people/grants/endorsements', { requests: [] }));
    renderStudio({ plugins, nav: facultyNav, path: '/endorse-hours' });

    expect(await screen.findByRole('heading', { name: 'No requests are waiting' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'See my classes' })).toBeInTheDocument();
  });
});

describe('approve GPU hours (admin)', () => {
  it('approves_with_the_requested_hours_and_a_default_expiry', async () => {
    const sent: unknown[] = [];
    server.use(
      serveApi('/api/people/grants/approvals', { requests: [{ ...request, status: 'endorsed', endorsed_by: 'Priya Nair' }] }),
      http.post(`*/api/people/grants/requests/${ID}/approve`, async ({ request: incoming }) => {
        sent.push(await incoming.json());
        return HttpResponse.json({ ...request, status: 'approved', granted_hours: 5 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const form = await screen.findByRole('form', { name: "Decide on Diya Patel's request" });
    expect(screen.getByText('Endorsed by Priya Nair')).toBeInTheDocument();
    expect(within(form).getByLabelText('Hours to give')).toHaveValue(5);
    await user.click(within(form).getByRole('button', { name: 'Approve' }));

    expect(await screen.findByText('Approved 5 hours for Diya Patel. They have been told.')).toBeInTheDocument();
    expect(sent).toHaveLength(1);
    expect(sent[0]).toMatchObject({ hours: 5, note: null });
    expect(JSON.stringify(sent[0])).toMatch(/"expires_at":"[^"]+Z"/);
  });

  it('declines_with_a_note', async () => {
    const sent: unknown[] = [];
    server.use(
      serveApi('/api/people/grants/approvals', { requests: [request] }),
      http.post(`*/api/people/grants/requests/${ID}/decline`, async ({ request: incoming }) => {
        sent.push(await incoming.json());
        return HttpResponse.json({ ...request, status: 'declined' });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const form = await screen.findByRole('form', { name: "Decide on Diya Patel's request" });
    expect(screen.getByText('Not endorsed yet')).toBeInTheDocument();
    await user.type(within(form).getByLabelText('Note for the student (optional)'), 'Use the lab hours first');
    await user.click(within(form).getByRole('button', { name: 'Decline' }));

    expect(await screen.findByText("Declined Diya Patel's request. They have been told.")).toBeInTheDocument();
    expect(sent).toEqual([{ note: 'Use the lab hours first' }]);
  });

  it('opens_one_decision_at_a_time', async () => {
    const other = { ...request, id: '0190d1a0-0000-7000-8000-0000000000c2', student_name: 'Arjun Gowda' };
    server.use(serveApi('/api/people/grants/approvals', { requests: [request, other] }));
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('form', { name: "Decide on Diya Patel's request" })).toBeInTheDocument();
    expect(screen.getByText('2 waiting')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: "Decide on Arjun Gowda's request" }));

    expect(screen.getByRole('form', { name: "Decide on Arjun Gowda's request" })).toBeInTheDocument();
    expect(screen.queryByRole('form', { name: "Decide on Diya Patel's request" })).not.toBeInTheDocument();
  });

  it('lists_recent_decisions_and_says_when_nothing_is_waiting', async () => {
    server.use(
      serveApi('/api/people/grants/approvals', {
        requests: [
          {
            ...request,
            status: 'approved',
            granted_hours: 4,
            expires_at: '2027-03-01T18:29:00Z',
            decided_at: '2027-01-05T09:00:00Z',
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting for you' })).toBeInTheDocument();
    const table = screen.getByRole('table', { name: 'Recently decided requests for GPU hours' });
    expect(table).toHaveTextContent('Approved');
    expect(table).toHaveTextContent('4 hours granted');
  });
});
