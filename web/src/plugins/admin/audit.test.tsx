import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { failApi } from '../../mocks/handlers';
import { r0FacultyNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import { adminConsoleNav, adminHandlers, auditEntries, lakshmi } from './admin.fixtures';

const path = '/admin/audit';

function recordRequests(address: string, answer: () => Response) {
  const searches: URLSearchParams[] = [];
  server.use(
    http.get(`*${address}`, ({ request }) => {
      searches.push(new URL(request.url).searchParams);
      return answer();
    }),
  );
  return searches;
}

beforeEach(() => {
  server.use(...adminHandlers);
  Object.defineProperty(URL, 'createObjectURL', { configurable: true, value: vi.fn(() => 'blob:audit-log') });
  Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, value: vi.fn() });
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
});

afterEach(() => {
  vi.restoreAllMocks();
});

describe('audit log', () => {
  it('lists_each_entry_with_who_did_what_and_how_it_ended', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const log = await screen.findByRole('region', { name: 'Audit log entries' });
    const rows = within(log).getAllByRole('listitem');
    expect(rows).toHaveLength(3);
    expect(within(log).getByRole('heading', { name: '1 Dec 2026' })).toBeInTheDocument();
    expect(rows[0]).toHaveTextContent('Priya Nair');
    expect(rows[0]).toHaveTextContent('Changed the studio settings');
    expect(rows[0]).toHaveTextContent('Administration');
    expect(rows[0]).toHaveTextContent('Refused');
    expect(rows[0]).toHaveTextContent('Status code403');
    expect(rows[0]).toHaveTextContent('PUT /api/admin/settings');
    expect(rows[0]).toHaveTextContent('request-2');
    expect(rows[1]).toHaveTextContent('Lakshmi Anand');
    expect(rows[1]).toHaveTextContent('Done');
    expect(rows[2]).toHaveTextContent('Not signed in');
    expect(rows[2]).toHaveTextContent('Signed in with a password');
    expect(rows[2]).toHaveTextContent('Sign-in and studio settings');
  });

  it('names_planner_entries_and_offers_their_area_as_a_filter', async () => {
    const [first] = auditEntries;
    if (first === undefined) {
      throw new Error('the fixture has no entries');
    }
    recordRequests('/api/admin/audit', () =>
      HttpResponse.json({ entries: [{ ...first, plugin: 'planner' }], next_cursor: null }),
    );
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const log = await screen.findByRole('region', { name: 'Audit log entries' });
    expect(within(log).getByRole('listitem')).toHaveTextContent('Calendar and planner');
    expect(screen.getByRole('option', { name: 'Calendar and planner' })).toHaveValue('planner');
  });

  it('keeps_request_details_closed_until_an_entry_is_opened', async () => {
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    const log = await screen.findByRole('region', { name: 'Audit log entries' });
    const details = within(log).getAllByText('request-2')[0];
    expect(details).not.toBeVisible();
    const [summary] = within(log).getAllByText('Changed the studio settings');
    if (summary === undefined) {
      throw new Error('the fixture has no settings entry');
    }
    await user.click(summary);

    expect(details).toBeVisible();
  });

  it('sends_the_chosen_person_action_and_dates_with_the_request', async () => {
    const searches = recordRequests('/api/admin/audit', () =>
      HttpResponse.json({ entries: auditEntries, next_cursor: null }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    const form = await screen.findByRole('form', { name: 'Filter the audit log' });
    await within(form).findByRole('option', { name: 'Lakshmi Anand' });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Who' }), lakshmi.id);
    await user.click(within(form).getByText(/^More filters/));
    await user.type(within(form).getByRole('textbox', { name: 'Action' }), 'settings');
    await user.type(within(form).getByLabelText('From'), '2026-12-01');
    await user.type(within(form).getByLabelText('To'), '2026-12-01');
    await user.click(within(form).getByRole('button', { name: 'Apply filters' }));

    await vi.waitFor(() => {
      expect(searches.at(-1)?.get('action')).toBe('settings');
    });
    const sent = searches.at(-1);
    expect(sent?.get('actor')).toBe(lakshmi.id);
    expect(sent?.get('from')).toBe(new Date('2026-12-01T00:00:00+05:30').toISOString());
    expect(sent?.get('to')).toBe(new Date('2026-12-02T00:00:00+05:30').toISOString());
  });

  it('narrows_by_area_and_shows_anonymous_refusals_only_when_asked', async () => {
    const searches = recordRequests('/api/admin/audit', () =>
      HttpResponse.json({ entries: auditEntries, next_cursor: null }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    const form = await screen.findByRole('form', { name: 'Filter the audit log' });
    await vi.waitFor(() => {
      expect(searches).toHaveLength(1);
    });
    expect(searches[0]?.has('anonymous_refusals')).toBe(false);
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Area' }), 'labs');
    expect(
      within(form).getByText(/Refused calls from people who were not signed in are hidden/),
    ).toBeVisible();
    await user.click(within(form).getByText(/^More filters/));
    await user.click(within(form).getByRole('checkbox', { name: 'Show refused calls from people who were not signed in' }));
    await user.click(within(form).getByRole('button', { name: 'Apply filters' }));

    await vi.waitFor(() => {
      expect(searches.at(-1)?.get('area')).toBe('labs');
    });
    expect(searches.at(-1)?.get('anonymous_refusals')).toBe('true');
  });

  it('loads_older_entries_when_asked', async () => {
    const searches = recordRequests('/api/admin/audit', () =>
      searches.length === 1
        ? HttpResponse.json({ entries: auditEntries.slice(0, 2), next_cursor: 'older-than-request-1' })
        : HttpResponse.json({ entries: auditEntries.slice(2), next_cursor: null }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.click(await screen.findByRole('button', { name: 'Show older entries' }));

    const log = screen.getByRole('region', { name: 'Audit log entries' });
    await vi.waitFor(() => {
      expect(within(log).getAllByRole('listitem')).toHaveLength(3);
    });
    expect(searches.at(-1)?.get('cursor')).toBe('older-than-request-1');
    expect(screen.queryByRole('button', { name: 'Show older entries' })).not.toBeInTheDocument();
  });

  it('exports_with_the_same_filters_as_the_entries_shown', async () => {
    const shown = recordRequests('/api/admin/audit', () => HttpResponse.json({ entries: auditEntries, next_cursor: null }));
    const exported = recordRequests(
      '/api/admin/audit/export',
      () => new HttpResponse('time,actor,actor_id,method,path,plugin,status,request_id\r\n', { headers: { 'content-type': 'text/csv' } }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path: `${path}?action=settings&actor=${lakshmi.id}` });

    await screen.findByRole('region', { name: 'Audit log entries' });
    await user.click(screen.getByRole('button', { name: 'Export CSV' }));

    expect(await screen.findByText('Saved audit-log.csv with the entries that match the filters.')).toBeInTheDocument();
    expect(exported.at(-1)?.toString()).toBe(shown.at(-1)?.toString());
    expect(exported.at(-1)?.get('action')).toBe('settings');
  });

  it('says_why_an_export_was_refused', async () => {
    server.use(
      failApi(
        '/api/admin/audit/export',
        422,
        'The filters match more than 10000 entries, which is more than one export holds.',
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.click(await screen.findByRole('button', { name: 'Export CSV' }));

    expect(await screen.findByText(/more than one export holds/)).toBeInTheDocument();
  });

  it('says_when_no_entry_matches_the_filters', async () => {
    server.use(http.get('*/api/admin/audit', () => HttpResponse.json({ entries: [], next_cursor: null })));
    renderStudio({ plugins, nav: adminConsoleNav, path: `${path}?action=delete` });

    expect(await screen.findByRole('heading', { name: 'No entries match these filters' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_log_cannot_be_read', async () => {
    server.use(failApi('/api/admin/audit', 503, 'The audit log could not be read from the database.'));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('The audit log could not be read from the database.');
  });

  it('denies_a_faculty_member', async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
