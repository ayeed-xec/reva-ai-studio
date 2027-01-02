import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import type { components } from '../../api/schema';
import { r0AdminNav, r0FacultyNav, r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

type Schemas = components['schemas'];

const ananya = '0190a5c2-7b1e-7c3a-9d40-5a1f2b3c4d5e';
const batch = '0190a5c2-7b1e-7c3a-9d40-000000000001';

function withEntries(nav: ShellNav, title: string, entries: { path: string; label: string }[]): ShellNav {
  return {
    ...nav,
    sections: [...nav.sections, { title, entries: entries.map((entry) => ({ plugin: 'gateway', ...entry })) }],
  };
}

const studentNav = withEntries(r0StudentNav, 'AI', [{ path: '/usage', label: 'My usage' }]);
const facultyNav = withEntries(r0FacultyNav, 'Teaching', [{ path: '/teaching/usage', label: 'Batch usage' }]);
const adminNav = withEntries(r0AdminNav, 'Administration', [
  { path: '/admin/usage', label: 'Token usage' },
  { path: '/admin/budgets', label: 'Token budgets' },
]);

const totals = (requests: number, input_tokens: number, output_tokens: number): Schemas['UsageTotals'] => ({
  requests,
  refused: 0,
  input_tokens,
  output_tokens,
});

const slice = (key: string, label: string, input: number, output: number): Schemas['UsageSlice'] => ({
  key,
  label,
  requests: 3,
  refused: 0,
  input_tokens: input,
  output_tokens: output,
});

const dailyBudget: Schemas['BudgetStatus'] = {
  period: 'day',
  measure: 'total',
  set_for: 'batch',
  limit_tokens: 20_000,
  top_up_tokens: 0,
  used_tokens: 16_500,
  remaining_tokens: 3500,
  percent_used: 82,
  warn_percent: 80,
  lifted: false,
  resets_at: '2026-12-04T18:30:00Z',
};

const mine: Schemas['MyUsage'] = {
  today: totals(12, 9000, 7500),
  this_month: totals(140, 120_000, 64_000),
  days: [
    { start: '2026-12-01', requests: 40, input_tokens: 30_000, output_tokens: 16_000 },
    { start: '2026-12-02', requests: 60, input_tokens: 50_000, output_tokens: 30_000 },
  ],
  by_model: [slice('reva-student-chat', 'reva-student-chat', 120_000, 64_000)],
  by_source: [slice('chat', 'Chat', 80_000, 40_000), slice('lab', 'Lab notebooks', 40_000, 24_000)],
  budgets: [dailyBudget],
  enforced: true,
};

const report: Schemas['UsageReport'] = {
  scope: 'everyone',
  from: '2026-11-05',
  to: '2026-12-04',
  bucket: 'day',
  totals: totals(900, 800_000, 400_000),
  series: mine.days,
  by_source: mine.by_source,
  by_model: mine.by_model,
  by_lab: [slice('', 'Not in a lab', 500_000, 250_000)],
  by_role: [slice('student', 'student', 700_000, 350_000)],
  by_batch: [slice(batch, 'BTech CSE 2026 A', 600_000, 300_000)],
  top_people: [slice(ananya, 'Ananya Rao', 90_000, 45_000)],
};

function cellsOf(row: HTMLElement) {
  return within(row)
    .getAllByRole('cell')
    .map((cell) => cell.textContent);
}

describe('token usage', () => {
  it('shows_a_person_their_tokens_and_what_is_left_of_their_budget', async () => {
    server.use(http.get('*/api/gateway/usage/me', () => HttpResponse.json(mine)));
    renderStudio({ plugins, nav: studentNav, path: '/usage' });

    expect(await screen.findByText('82% used')).toBeInTheDocument();
    expect(screen.getByText(/16,500 of 20,000 input and output tokens\. 3,500 left\./)).toBeInTheDocument();
    expect(screen.getByText(/Set for your batch\./)).toBeInTheDocument();
    expect(screen.getByText('16,500')).toBeInTheDocument();
    expect(screen.getByText('9,000 in, 7,500 out')).toBeInTheDocument();
    const sources = screen.getByRole('table', { name: 'Your tokens this month by source' });
    expect(cellsOf(within(sources).getByRole('row', { name: /Lab notebooks/ }))).toEqual([
      'Lab notebooks',
      '3',
      '64,00040,000 in, 24,000 out',
    ]);
  });

  it('says_when_budgets_are_only_measured', async () => {
    server.use(http.get('*/api/gateway/usage/me', () => HttpResponse.json({ ...mine, enforced: false })));
    renderStudio({ plugins, nav: studentNav, path: '/usage' });

    expect(await screen.findByText(/measured but not enforced yet/)).toBeInTheDocument();
  });

  it('breaks_usage_down_for_admins_and_filters_by_source', async () => {
    const asked: URLSearchParams[] = [];
    server.use(
      http.get('*/api/gateway/usage/report', ({ request }) => {
        asked.push(new URL(request.url).searchParams);
        return HttpResponse.json(report);
      }),
      http.get('*/api/people/cohorts', () => HttpResponse.json({ cohorts: [] })),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/usage' });

    const people = await screen.findByRole('table', { name: 'People who used the most tokens' });
    expect(within(people).getByRole('link', { name: 'Ananya Rao' })).toHaveAttribute(
      'href',
      `/admin/usage/people/${ananya}`,
    );
    await user.click(screen.getByRole('tab', { name: 'Role' }));
    expect(screen.getByRole('table', { name: 'Tokens by role' })).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'Source' }), 'chat');

    await expect.poll(() => asked.at(-1)?.get('source')).toBe('chat');
    expect(asked.at(-1)?.get('bucket')).toBe('day');
  });

  it('lets_faculty_see_their_batches_without_the_role_breakdown', async () => {
    server.use(http.get('*/api/gateway/usage/report', () => HttpResponse.json(report)));
    const { user } = renderStudio({ plugins, nav: facultyNav, path: '/teaching/usage' });

    expect(await screen.findByRole('heading', { name: 'Batch usage' })).toBeInTheDocument();
    await user.click(await screen.findByRole('tab', { name: 'Batch' }));
    expect(await screen.findByRole('table', { name: 'Tokens by batch' })).toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Role' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'Access keys' })).not.toBeInTheDocument();
    expect(screen.queryByRole('table', { name: 'Tokens by role' })).not.toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'Role' })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Ananya Rao' })).toHaveAttribute('href', `/teaching/usage/people/${ananya}`);
  });

  it('tells_faculty_without_a_batch_why_there_is_nothing_to_show', async () => {
    server.use(http.get('*/api/gateway/usage/report', () => HttpResponse.json({ ...report, scope: 'no_batches' })));
    renderStudio({ plugins, nav: facultyNav, path: '/teaching/usage' });

    expect(await screen.findByText('You do not teach a batch yet')).toBeInTheDocument();
    expect(screen.queryByRole('table', { name: 'Tokens by batch' })).not.toBeInTheDocument();
  });

  it('downloads_the_usage_as_csv', async () => {
    server.use(
      http.get('*/api/gateway/usage/report', () => HttpResponse.json(report)),
      http.get('*/api/people/cohorts', () => HttpResponse.json({ cohorts: [] })),
      http.get('*/api/gateway/usage/export', () =>
        HttpResponse.text('day,person_id,name\n2026-12-01,a,Ananya Rao\n', { headers: { 'content-type': 'text/csv' } }),
      ),
    );
    Object.defineProperty(URL, 'createObjectURL', { configurable: true, value: vi.fn(() => 'blob:usage') });
    Object.defineProperty(URL, 'revokeObjectURL', { configurable: true, value: vi.fn() });
    const download = vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => undefined);
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/usage' });

    await user.click(await screen.findByRole('button', { name: 'Export CSV' }));

    expect(await screen.findByText(/one row per person, day, source and model/)).toBeInTheDocument();
    expect(download).toHaveBeenCalledOnce();
    download.mockRestore();
  });

  it('gives_one_person_extra_tokens_with_a_reason', async () => {
    let topUp: unknown;
    server.use(
      http.get('*/api/gateway/usage/people/:user', () =>
        HttpResponse.json({ user_id: ananya, report, recent: [], budgets: [dailyBudget] }),
      ),
      http.post('*/api/gateway/budgets/people/:user/top-up', async ({ request }) => {
        topUp = await request.json();
        return HttpResponse.json({ user_id: ananya, budgets: [dailyBudget] });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/usage/people/${ananya}` });

    expect(await screen.findByRole('heading', { name: 'Ananya Rao: token usage' })).toBeInTheDocument();
    const add = screen.getByRole('button', { name: 'Add tokens' });
    expect(add).toBeDisabled();
    await user.type(screen.getByRole('textbox', { name: 'Reason' }), 'Project demo');
    await user.click(add);

    expect(await screen.findByText('Added 10,000 tokens to this day.')).toBeInTheDocument();
    expect(topUp).toEqual({ period: 'day', tokens: 10_000, reason: 'Project demo' });
  });
});

describe('token budgets', () => {
  const book: Schemas['BudgetBook'] = {
    enforced: false,
    budgets: [
      {
        id: '0190a5c2-7b1e-7c3a-9d40-00000000b001',
        target: { kind: 'role', role: 'student' },
        target_name: '',
        period: 'day',
        measure: 'total',
        limit_tokens: 20_000,
        warn_percent: 80,
        reason: '',
        updated_at: '2026-12-01T09:00:00Z',
      },
    ],
    changes: [
      {
        id: '0190a5c2-7b1e-7c3a-9d40-00000000c001',
        action: 'set',
        target: { kind: 'role', role: 'student' },
        before: null,
        after: null,
        reason: 'Start of semester',
        changed_by: '0190a5c2-7b1e-7c3a-9d40-00000000a001',
        changed_by_name: 'Lakshmi Anand',
        changed_at: '2026-12-01T09:00:00Z',
      },
    ],
  };

  it('lists_budgets_the_enforcement_switch_and_the_change_history', async () => {
    server.use(http.get('*/api/gateway/budgets', () => HttpResponse.json(book)));
    renderStudio({ plugins, nav: adminNav, path: '/admin/budgets' });

    const budgets = await screen.findByRole('table', { name: 'Token budgets' });
    expect(cellsOf(within(budgets).getByRole('row', { name: /Students/ })).slice(0, 2)).toEqual([
      'StudentsRole',
      '20,000 a dayInput and output tokens, warns at 80%',
    ]);
    expect(screen.getByText('Measure only')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /Enforce token budgets/ })).toHaveAttribute(
      'href',
      '/admin/settings/features',
    );
    const history = screen.getByRole('table', { name: 'Latest budget changes' });
    expect(within(history).getByText('Lakshmi Anand')).toBeInTheDocument();
    expect(within(history).getByText('Start of semester')).toBeInTheDocument();
  });

  it('sets_an_explicit_no_limit_budget_for_a_role', async () => {
    let saved: unknown;
    server.use(
      http.get('*/api/gateway/budgets', () => HttpResponse.json(book)),
      http.put('*/api/gateway/budgets', async ({ request }) => {
        saved = await request.json();
        return HttpResponse.json(book.budgets[0]);
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/budgets' });

    await user.selectOptions(await screen.findByRole('combobox', { name: 'Role' }), 'researcher');
    await user.click(screen.getByRole('checkbox', { name: /No limit/ }));
    await user.click(screen.getByRole('button', { name: 'Save budget' }));

    expect(await screen.findByText('The budget is saved.')).toBeInTheDocument();
    expect(saved).toEqual({
      target: { kind: 'role', role: 'researcher' },
      period: 'day',
      measure: 'total',
      limit_tokens: null,
      warn_percent: 80,
      reason: '',
    });
  });

  it('needs_a_reason_before_giving_one_person_a_budget', async () => {
    server.use(
      http.get('*/api/gateway/budgets', () => HttpResponse.json(book)),
      http.get('*/api/people/users', () =>
        HttpResponse.json({
          users: [
            {
              id: ananya,
              display_name: 'Ananya Rao',
              roles: [],
              email: null,
              username: null,
              created_at: '2026-07-01T00:00:00Z',
              cohorts: [],
              signed_in_at: null,
            },
          ],
        }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/budgets' });

    await user.click(await screen.findByRole('radio', { name: 'One person' }));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'Person' }), ananya);
    const save = screen.getByRole('button', { name: 'Save budget' });
    expect(save).toBeDisabled();
    await user.type(screen.getByRole('textbox', { name: 'Reason' }), 'Exam adjustment');

    expect(save).toBeEnabled();
  });

  it('removes_a_budget', async () => {
    let removed = '';
    server.use(
      http.get('*/api/gateway/budgets', () => HttpResponse.json(book)),
      http.delete('*/api/gateway/budgets/:id', ({ params }) => {
        removed = String(params.id);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/budgets' });

    await user.click(await screen.findByRole('button', { name: 'Remove the daily budget for Students' }));
    expect(removed).toBe('');
    await user.click(screen.getByRole('button', { name: 'Remove budget' }));

    expect(await screen.findByText('The budget is removed.')).toBeInTheDocument();
    expect(removed).toBe(book.budgets[0]?.id);
  });
});
