import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { BatchRequest } from './api';

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [{ title: 'Teaching', entries: [{ plugin: 'people', path: '/batches', label: 'My batches' }] }],
};

const adminNav: ShellNav = {
  person: { display_name: 'Lab Admin', roles: ['Admin'] },
  sections: [{ title: 'Administration', entries: [{ plugin: 'people', path: '/admin/requests', label: 'Requests' }] }],
};

const asked: BatchRequest = {
  id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4e01',
  person_id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4e02',
  person_name: 'Priya Nair',
  email: 'priya.nair@example.edu',
  note: 'Please add me to CSE 3A, year 3.',
  state: 'pending',
  requested_at: '2026-12-01T09:00:00Z',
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

describe('teachers without a batch', () => {
  it('lets_a_teacher_without_a_batch_ask_the_ai_lab_to_add_them', async () => {
    let sent: unknown;
    server.use(
      serveApi('/api/people/teaching/cohorts', { cohorts: [] }),
      http.post('*/api/people/batch-requests', async ({ request }) => {
        sent = await request.json();
        server.use(serveApi('/api/people/batch-requests/mine', { request: asked }));
        return HttpResponse.json({ request: asked }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByRole('heading', { name: 'You are not in a batch yet' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Ask the AI Lab to add you' }));
    const dialog = await screen.findByRole('dialog', { name: 'Ask the AI Lab to add you' });
    const note = within(dialog).getByRole('textbox', { name: /Message to the AI Lab administrators/ });
    expect(note).toHaveValue('Please add me, Priya Nair, as a teacher of the batch I teach this term. Batch name and year: ');
    await user.type(note, 'CSE 3A, year 3');
    await user.click(within(dialog).getByRole('button', { name: 'Send the request' }));

    expect(await screen.findByText(/You asked the AI Lab administrators to add you/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Ask the AI Lab to add you' })).not.toBeInTheDocument();
    expect(sent).toEqual({
      note: 'Please add me, Priya Nair, as a teacher of the batch I teach this term. Batch name and year: CSE 3A, year 3',
    });
  });

  it('shows_the_request_to_an_admin_with_a_count_and_marks_it_added', async () => {
    let decision: unknown;
    server.use(
      admin(['people.approve_request', 'people.manage_cohorts']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/people/batch-requests/open', { requests: [asked] }),
      http.post(`*/api/people/batch-requests/${asked.id}/decide`, async ({ request }) => {
        decision = await request.json();
        server.use(serveApi('/api/people/batch-requests/open', { requests: [] }));
        return HttpResponse.json({ requests: [] });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const section = await screen.findByRole('region', { name: 'Teachers without a batch' });
    expect(await within(section).findByText('1 waiting')).toBeInTheDocument();
    const table = within(section).getByRole('table', { name: 'Teachers asking to be added to a batch' });
    expect(table).toHaveTextContent('Please add me to CSE 3A, year 3.');
    await user.click(within(table).getByRole('button', { name: 'Mark Priya Nair as added' }));

    expect(await screen.findByText('Marked Priya Nair as added to a batch.')).toBeInTheDocument();
    expect(decision).toEqual({ added: true });
    expect(await within(section).findByText('No batch requests are waiting.')).toBeInTheDocument();
  });
});
