import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { adminNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { Allocation, HeldBooking } from './api';

const allocationPath = '/api/booking/allocation';
const path = '/admin/allocation';

const running: HeldBooking = {
  id: '0195a3c2-0000-7000-8000-000000000011',
  holder_name: 'Diya Patel',
  pool: 'student',
  state: 'active',
  slice_id: 'S3',
  starts_at: '2026-12-03T04:30:00Z',
  ends_at: '2026-12-03T06:30:00Z',
  check_in_closes_at: null,
  checked_in_at: '2026-12-03T04:32:00Z',
  session_started_at: '2026-12-03T04:32:00Z',
  ended_at: null,
  minutes_held: null,
  created_at: '2026-12-02T10:00:00Z',
  loan: null,  kind: 'gpu',
  connect_command: null,
  session_note: null,
};

const allocation: Allocation = {
  read_at: '2026-12-03T05:00:00Z',
  last_reconciled_at: '2026-12-03T04:59:00Z',
  unread_namespaces: [],
  slices: [
    {
      id: 'T0',
      node: 'worker-2',
      gpu_index: 0,
      mig_instance: null,
      size_gb: 96,
      pool: 'student',
      purpose: 'Teaching model',
      bookable: false,
      checked: true,
      drift: false,
      holding: null,
    },
    {
      id: 'S3',
      node: 'worker-2',
      gpu_index: 1,
      mig_instance: 3,
      size_gb: 24,
      pool: 'student',
      purpose: 'Student bookings',
      bookable: true,
      checked: true,
      drift: false,
      holding: running,
    },
    {
      id: 'S4',
      node: 'worker-2',
      gpu_index: 1,
      mig_instance: 4,
      size_gb: 24,
      pool: 'student',
      purpose: 'Student bookings',
      bookable: true,
      checked: true,
      drift: true,
      holding: null,
    },
    {
      id: 'R1',
      node: 'worker-1',
      gpu_index: 0,
      mig_instance: 1,
      size_gb: 48,
      pool: 'researcher',
      purpose: 'Researcher sessions',
      bookable: true,
      checked: true,
      drift: false,
      holding: null,
    },
  ],
  bookings: [
    running,
    {
      ...running,
      id: '0195a3c2-0000-7000-8000-000000000012',
      holder_name: 'Karthik Nair',
      state: 'released',
      slice_id: 'S4',
      starts_at: '2026-12-03T02:30:00Z',
      ends_at: '2026-12-03T04:30:00Z',
      checked_in_at: null,
      session_started_at: null,
    },
  ],
  standby: [
    {
      ...running,
      id: '0195a3c2-0000-7000-8000-000000000013',
      holder_name: 'Meera Iyer',
      state: 'standby',
      slice_id: null,
      starts_at: null,
      ends_at: null,
      checked_in_at: null,
      session_started_at: null,
    },
  ],
  drift: [
    {
      kind: 'unadvertised_slices',
      detail:
        "worker-2 advertises 1 nvidia.com/mig-1g.24gb, but slices S3, S4 are configured on it. Check the node's GPU partitioning or the GPU shares in the server configuration file (ask IT to change it).",
      slice_ids: ['S3', 'S4'],
      first_seen_at: '2026-12-03T03:00:00Z',
      last_seen_at: '2026-12-03T04:59:00Z',
    },
  ],
  lending: { student_lends: false, researcher_lends: true },
  loans: [
    {
      booking_id: '0195a3c2-0000-7000-8000-000000000021',
      borrower_name: 'Diya Patel',
      borrower_pool: 'student',
      lender_pool: 'researcher',
      slice_id: 'R1',
      starts_at: '2026-12-03T04:30:00Z',
      notice_at: '2026-12-03T04:50:00Z',
      stops_at: '2026-12-03T04:55:00Z',
      ended_at: null,
    },
  ],
};

describe('gpu allocation', () => {
  it('shows_each_slice_by_node_with_its_holder_and_drift', async () => {
    server.use(serveApi(allocationPath, allocation));
    renderStudio({ plugins, nav: adminNav, path });

    const s3 = await screen.findByRole('region', { name: 'GPU share S3 (24 GB)' });
    expect(s3).toHaveTextContent('Diya Patel');
    expect(s3).toHaveTextContent('In use');
    expect(screen.getByRole('region', { name: 'GPU share S4 (24 GB)' })).toHaveTextContent('Unbooked use');
    expect(screen.getByRole('region', { name: 'GPU share T0 (96 GB)' })).toHaveTextContent('Shared service');
    expect(screen.getByRole('region', { name: 'worker-1' })).toHaveTextContent('Available to book');
    expect(screen.getByText(/worker-2 advertises 1 nvidia.com\/mig-1g.24gb/)).toBeInTheDocument();
    const today = screen.getByRole('table', { name: 'Bookings today' });
    expect(within(today).getAllByRole('row')).toHaveLength(3);
    expect(within(screen.getByRole('table', { name: 'Waiting list' })).getByText('Meera Iyer')).toBeInTheDocument();
  });

  it('stops_and_releases_a_running_session', async () => {
    let released = '';
    server.use(
      serveApi(allocationPath, allocation),
      http.post('*/api/booking/allocation/bookings/:id/release', ({ params }) => {
        released = String(params.id);
        return HttpResponse.json({ ...running, state: 'completed', minutes_held: 40 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.click(await screen.findByRole('button', { name: 'Stop and release S3' }));
    expect(released).toBe('');
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Stop and release it' }));

    expect(await screen.findByText('Stopped the session on S3. 40 min of GPU time was charged.')).toBeInTheDocument();
    expect(released).toBe(running.id);
  });

  it('queues_the_time_rules_and_the_cluster_check', async () => {
    server.use(
      serveApi(allocationPath, allocation),
      http.post('*/api/booking/allocation/time-rules', () =>
        HttpResponse.json(
          { message: 'No-shows, idle sessions and finished slots are being processed now.' },
          { status: 202 },
        ),
      ),
      http.post('*/api/booking/allocation/reconcile', () =>
        HttpResponse.json({ message: 'The slices are being compared with the cluster now.' }, { status: 202 }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.click(await screen.findByRole('button', { name: 'End expired bookings now' }));
    await user.click(screen.getByRole('button', { name: 'Compare with what is running' }));

    expect(
      await screen.findByText('No-shows, idle sessions and finished slots are being processed now.'),
    ).toBeInTheDocument();
    expect(await screen.findByText('The slices are being compared with the cluster now.')).toBeInTheDocument();
  });

  it('shows_which_directions_lend_and_lists_every_loan', async () => {
    server.use(serveApi(allocationPath, allocation));
    renderStudio({ plugins, nav: adminNav, path });

    const loans = await screen.findByRole('table', { name: 'GPU loans' });
    expect(within(loans).getByText('Diya Patel')).toBeInTheDocument();
    expect(within(loans).getByText('Research pool')).toBeInTheDocument();
    expect(within(loans).getByText(/Told at \d{2}:\d{2}, stops \d{2}:\d{2}/)).toBeInTheDocument();
    expect(screen.getByText('Lending: on')).toBeInTheDocument();
    expect(screen.getByText('Lending: off')).toBeInTheDocument();
  });

  it('turns_lending_on_for_one_direction', async () => {
    let sent: unknown;
    server.use(
      serveApi(allocationPath, allocation),
      http.put('*/api/booking/allocation/lending/:lender', async ({ params, request }) => {
        sent = { lender: params.lender, ...((await request.json()) as object) };
        return HttpResponse.json({ student_lends: true, researcher_lends: true });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.click(await screen.findByRole('button', { name: 'Turn on: Researchers can borrow idle student GPUs' }));
    const dialog = await screen.findByRole('dialog', { name: 'Turn on lending?' });
    expect(sent).toBeUndefined();
    await user.click(within(dialog).getByRole('button', { name: 'Turn on' }));

    expect(await screen.findByText(/Lending from the student pool is on/)).toBeInTheDocument();
    expect(sent).toEqual({ lender: 'student', enabled: true });
  });

  it('says_what_to_do_when_nothing_has_been_lent', async () => {
    server.use(
      serveApi(allocationPath, {
        ...allocation,
        lending: { student_lends: false, researcher_lends: false },
        loans: [],
      }),
    );
    renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('heading', { name: 'No GPU has been lent yet' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Let / })).not.toBeInTheDocument();
  });

  it('says_when_the_slices_have_not_been_checked_against_the_cluster', async () => {
    server.use(serveApi(allocationPath, { ...allocation, last_reconciled_at: null, drift: [] }));
    renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByText(/^Not compared with what is running yet\./)).toBeInTheDocument();
    expect(screen.getAllByText(/Not compared/)).toHaveLength(1);
  });

  it('says_not_compared_only_once_before_the_first_comparison', async () => {
    server.use(
      serveApi(allocationPath, {
        ...allocation,
        last_reconciled_at: null,
        drift: [],
        slices: allocation.slices.map((slice) => ({ ...slice, checked: false, drift: false, holding: null })),
      }),
    );
    renderStudio({ plugins, nav: adminNav, path });

    const slice = await screen.findByRole('region', { name: 'GPU share R1 (48 GB)' });
    expect(within(slice).queryByText(/Not compared/)).not.toBeInTheDocument();
    expect(screen.getAllByText(/Not compared/)).toHaveLength(1);
    expect(screen.getByRole('button', { name: 'End expired bookings now' })).toHaveAttribute(
      'title',
      expect.stringMatching(/Ends bookings whose time is up/),
    );
  });

  it('names_the_namespaces_the_cluster_check_could_not_read', async () => {
    server.use(
      serveApi(allocationPath, {
        ...allocation,
        unread_namespaces: [
          {
            namespace: 'reva-inference',
            reason:
              'the service account may not list pods in namespace `reva-inference`; ask the cluster administrator to grant that permission',
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: adminNav, path });

    const notice = await screen.findByRole('region', { name: 'Namespaces the check could not read' });
    expect(within(notice).getByText('reva-inference')).toBeInTheDocument();
    expect(within(notice).getByText(/ask the cluster administrator to grant that permission/)).toBeInTheDocument();
  });

  it('says_when_no_slices_are_configured', async () => {
    server.use(serveApi(allocationPath, { ...allocation, slices: [], bookings: [], standby: [], drift: [] }));
    renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('heading', { name: 'No GPU shares are configured' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_allocation_is_fetched', async () => {
    server.use(holdApi(allocationPath));
    renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByText('Loading the GPU bookings')).toBeInTheDocument();
  });

  it('offers_retry_when_the_allocation_cannot_be_loaded', async () => {
    server.use(
      failApi(allocationPath, 503, 'The booking records could not be read or written. Try again in a minute.'),
    );
    renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('The booking records could not be read or written.');
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi(allocationPath, 403, 'booking.manage is required'));
    renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
