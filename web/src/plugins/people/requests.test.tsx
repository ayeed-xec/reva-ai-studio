import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { WindowRequest } from './api';

const windowId = '0193a1c4-5b6e-7c00-8d00-000000000332';

const adminNav: ShellNav = {
  person: { display_name: 'Lab Admin', roles: ['Admin'] },
  sections: [
    {
      title: 'Administration',
      entries: [
        { plugin: 'people', path: '/admin/requests', label: 'Requests' },
        { plugin: 'queue', path: '/admin/training-queue', label: 'Waiting training jobs' },
      ],
    },
  ],
};

function admin(permissions: string[]) {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000009',
    display_name: 'Lab Admin',
    roles: ['Admin'],
    permissions,
    everywhere: permissions,
    labs: [],
    batches: [],
  });
}

const request: WindowRequest = {
  id: windowId,
  requester: 'Dr Meera Rao',
  starts_at: '2026-12-01T14:30:00Z',
  ends_at: '2026-12-02T02:30:00Z',
  gpu_shares: 4,
  reason: 'Pre-train a 7B model',
  state: 'requested',
  decided_at: null,
};

describe('requests (admin)', () => {
  it('shows_gpu_hours_and_whole_gpu_time_on_one_page_and_approves_a_window', async () => {
    let approved = false;
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/queue/window-requests', [request]),
      http.post(`*/api/queue/window-requests/${windowId}/approve`, () => {
        approved = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Requests', level: 1 })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'GPU hours' })).toBeInTheDocument();
    const table = await screen.findByRole('table', { name: 'Whole-GPU requests waiting for a decision' });
    expect(table).toHaveTextContent('Pre-train a 7B model');
    await user.click(within(table).getByRole('button', { name: "Approve Dr Meera Rao's window" }));

    expect(await screen.findByText(/Approved Dr Meera Rao's window/)).toBeInTheDocument();
    expect(approved).toBe(true);
  });

  it('says_when_no_whole_gpu_requests_are_waiting', async () => {
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/queue/window-requests', []),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'No requests are waiting' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Nothing is waiting' })).toBeInTheDocument();
  });

  it('leaves_out_whole_gpu_time_without_the_right_to_decide_it', async () => {
    server.use(admin(['people.approve_request']), serveApi('/api/people/grants/approvals', { requests: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Whole-GPU time' })).not.toBeInTheDocument();
  });

  it.each(['/admin/gpu-hours', '/admin/whole-gpu'])('sends_the_old_address_%s_to_requests', async (path) => {
    server.use(admin(['people.approve_request']), serveApi('/api/people/grants/approvals', { requests: [] }));
    const { router } = renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('heading', { name: 'Requests', level: 1 })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/admin/requests');
  });
});
