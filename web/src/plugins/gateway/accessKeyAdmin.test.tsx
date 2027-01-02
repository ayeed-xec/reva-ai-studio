import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import type { components } from '../../api/schema';
import { r0AdminNav, r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

type Schemas = components['schemas'];
type HeldAccessKey = Schemas['HeldAccessKey'];
type AccessKeySettings = Schemas['AccessKeySettings'];
type AccessKeySettingsChange = Schemas['AccessKeySettingsChange'];

const everyKeyPath = '/admin/access-keys';
const rulesPath = '/admin/settings/access-keys';
const usagePath = '/admin/usage';

function withEntries(nav: ShellNav): ShellNav {
  return {
    ...nav,
    sections: [
      ...nav.sections,
      {
        title: 'Administration',
        entries: [
          { plugin: 'gateway', path: everyKeyPath, label: "Everyone's access keys" },
          { plugin: 'gateway', path: rulesPath, label: 'Access key rules' },
          { plugin: 'gateway', path: usagePath, label: 'Token usage' },
        ],
      },
    ],
  };
}

const adminNav = withEntries(r0AdminNav);

const ananya = '0190a5c2-7b1e-7c3a-9d40-5a1f2b3c4d5e';
const rahul = '0190a5c2-7b1e-7c3a-9d40-5a1f2b3c4d5f';

function held(change: Partial<HeldAccessKey>): HeldAccessKey {
  return {
    id: '0196a5c0-0000-7000-8000-000000000011',
    name: 'opencode on my laptop',
    owner: {
      user_id: ananya,
      display_name: 'Ananya Rao',
      email: 'ananya.rao@reva.example',
      role: 'student',
      role_name: 'Student',
      disabled: false,
    },
    state: 'active',
    created_at: '2026-12-01T09:00:00Z',
    last_used_at: '2026-12-04T09:00:00Z',
    expires_at: '2027-03-01T09:00:00Z',
    revoked_at: null,
    revoked_by: null,
    revoke_reason: null,
    usage: { requests: 420, refused: 2, input_tokens: 90_000, output_tokens: 30_000 },
    ...change,
  };
}

const working = held({});
const revoked = held({
  id: '0196a5c0-0000-7000-8000-000000000012',
  name: 'Shared in a repository',
  owner: {
    user_id: rahul,
    display_name: 'Rahul Menon',
    email: 'rahul.menon@reva.example',
    role: 'faculty',
    role_name: 'Faculty',
    disabled: false,
  },
  state: 'revoked',
  last_used_at: null,
  revoked_at: '2026-12-03T09:00:00Z',
  revoked_by: 'Meera Iyer',
  revoke_reason: 'The key was pushed to a public repository.',
  usage: { requests: 0, refused: 0, input_tokens: 0, output_tokens: 0 },
});

function serveEveryKey(initial: readonly HeldAccessKey[]) {
  let keys = [...initial];
  const asked: (string | null)[] = [];
  const reasons: { id: string; reason: string }[] = [];
  const handlers = [
    http.get('*/api/gateway/access-keys/all', ({ request }) => {
      const state = new URL(request.url).searchParams.get('state');
      asked.push(state);
      return HttpResponse.json({
        keys: keys.filter((key) => state === null || key.state === state),
        truncated: false,
      });
    }),
    http.post('*/api/gateway/access-keys/:id/revoke', async ({ request, params }) => {
      const body = (await request.json()) as { reason: string };
      reasons.push({ id: String(params.id), reason: body.reason });
      keys = keys.map((key) =>
        key.id === params.id
          ? { ...key, state: 'revoked', revoked_at: '2026-12-05T09:00:00Z', revoke_reason: body.reason }
          : key,
      );
      return new HttpResponse(null, { status: 204 });
    }),
  ];
  return { handlers, asked, reasons };
}

const settings: AccessKeySettings = {
  default_lifetime_days: 90,
  max_lifetime_days: 180,
  keys_per_person: 5,
  requests_per_minute: 60,
  lab_priority: true,
  pause_in_restricted_labs: true,
  role_budgets: [
    { role: 'admin', name: 'Admin', daily_tokens: null },
    { role: 'faculty', name: 'Faculty', daily_tokens: null },
    { role: 'student', name: 'Student', daily_tokens: 200_000 },
    { role: 'inference_only', name: 'Inference only', daily_tokens: null },
  ],
  ranges: {
    lifetime_days: { min: 1, max: 365 },
    keys_per_person: { min: 1, max: 50 },
    requests_per_minute: { min: 1, max: 6000 },
    daily_tokens: { min: 1000, max: 1_000_000_000 },
  },
};

function serveSettings() {
  const saved: AccessKeySettingsChange[] = [];
  const handlers = [
    http.get('*/api/gateway/access-keys/settings', () => HttpResponse.json(settings)),
    http.put('*/api/gateway/access-keys/settings', async ({ request }) => {
      const change = (await request.json()) as AccessKeySettingsChange;
      saved.push(change);
      return HttpResponse.json({
        ...settings,
        ...change,
        role_budgets: settings.role_budgets.map((budget) => ({
          ...budget,
          daily_tokens: change.role_budgets.find((row) => row.role === budget.role)?.daily_tokens ?? null,
        })),
      });
    }),
  ];
  return { handlers, saved };
}

describe("everyone's access keys", () => {
  it('lists_working_keys_with_who_holds_them_their_role_and_what_they_used', async () => {
    const served = serveEveryKey([working, revoked]);
    server.use(...served.handlers);
    renderStudio({ plugins, nav: adminNav, path: everyKeyPath });

    const table = await screen.findByRole('table', { name: "Everyone's access keys" });
    const row = within(table).getByRole('row', { name: /opencode on my laptop/ });
    expect(row).toHaveTextContent('Ananya Rao');
    expect(row).toHaveTextContent('ananya.rao@reva.example');
    expect(within(row).getByText('Student')).toBeInTheDocument();
    expect(within(row).getByText('Created 1 Dec 2026')).toBeInTheDocument();
    expect(within(row).getByRole('cell', { name: '4 Dec 2026' })).toBeInTheDocument();
    expect(within(row).getByText('Until 1 Mar 2027')).toBeInTheDocument();
    expect(within(row).getByText('420 requests')).toBeInTheDocument();
    expect(within(row).getByText('1,20,000')).toBeInTheDocument();
    expect(within(row).getByText('Working')).toBeInTheDocument();
    expect(within(table).queryByText('Shared in a repository')).not.toBeInTheDocument();
    expect(served.asked).toEqual(['active']);
  });

  it('shows_revoked_keys_with_who_revoked_them_and_why_and_offers_no_revoke', async () => {
    const served = serveEveryKey([working, revoked]);
    server.use(...served.handlers);
    const { user } = renderStudio({ plugins, nav: adminNav, path: everyKeyPath });

    await screen.findByRole('table', { name: "Everyone's access keys" });
    await user.selectOptions(screen.getByRole('combobox', { name: 'Show' }), 'Revoked keys');

    expect(
      await screen.findByText('Revoked on 3 Dec 2026 by Meera Iyer: The key was pushed to a public repository.'),
    ).toBeInTheDocument();
    const table = screen.getByRole('table', { name: "Everyone's access keys" });
    expect(within(table).getByRole('cell', { name: 'Never used' })).toBeInTheDocument();
    expect(within(table).queryByRole('button', { name: /Revoke/ })).not.toBeInTheDocument();
    expect(served.asked).toEqual(['active', 'revoked']);
  });

  it('asks_for_every_key_when_every_key_is_chosen_and_finds_a_person_by_name', async () => {
    const served = serveEveryKey([working, revoked]);
    server.use(...served.handlers);
    const { user } = renderStudio({ plugins, nav: adminNav, path: everyKeyPath });

    await screen.findByRole('table', { name: "Everyone's access keys" });
    await user.selectOptions(screen.getByRole('combobox', { name: 'Show' }), 'Every key');
    expect(await screen.findByText('Shared in a repository')).toBeInTheDocument();
    expect(served.asked).toEqual(['active', null]);

    await user.type(screen.getByRole('searchbox', { name: 'Find a key or a person' }), 'rahul');
    expect(screen.queryByText('opencode on my laptop')).not.toBeInTheDocument();
    expect(screen.getByText('Rahul Menon')).toBeInTheDocument();

    await user.type(screen.getByRole('searchbox', { name: 'Find a key or a person' }), ' nobody');
    expect(screen.getByText('No key or person matches what you typed. Clear the box to see them all.')).toBeInTheDocument();
  });

  it('revokes_a_key_only_with_a_reason_and_sends_that_reason', async () => {
    const served = serveEveryKey([working]);
    server.use(...served.handlers);
    const { user } = renderStudio({ plugins, nav: adminNav, path: everyKeyPath });

    await user.click(await screen.findByRole('button', { name: 'Revoke opencode on my laptop of Ananya Rao' }));
    const dialog = screen.getByRole('dialog', { name: 'Revoke "opencode on my laptop"?' });
    expect(dialog).toHaveTextContent('This key of Ananya Rao stops working at once');
    await user.click(within(dialog).getByRole('button', { name: 'Revoke the key' }));
    expect(within(dialog).getByText('Write a short reason first.')).toBeInTheDocument();
    expect(served.reasons).toEqual([]);

    await user.type(within(dialog).getByRole('textbox', { name: 'Why are you revoking it?' }), 'Left the course');
    await user.click(within(dialog).getByRole('button', { name: 'Revoke the key' }));

    expect(await screen.findByText(/Revoked "opencode on my laptop" of Ananya Rao/)).toBeInTheDocument();
    expect(served.reasons).toEqual([{ id: working.id, reason: 'Left the course' }]);
    await waitFor(() => {
      expect(screen.getByText('Nobody holds a key of this kind. Choose another kind under Show.')).toBeInTheDocument();
    });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('says_when_an_account_is_disabled_and_when_the_holder_has_left', async () => {
    const left = held({
      id: '0196a5c0-0000-7000-8000-000000000013',
      name: 'Old script',
      owner: { user_id: rahul, display_name: null, email: null, role: null, role_name: null, disabled: false },
    });
    const off = held({ owner: { ...working.owner, disabled: true } });
    server.use(...serveEveryKey([off, left]).handlers);
    renderStudio({ plugins, nav: adminNav, path: everyKeyPath });

    const table = await screen.findByRole('table', { name: "Everyone's access keys" });
    expect(within(table).getByText('Account disabled')).toBeInTheDocument();
    const row = within(table).getByRole('row', { name: /Old script/ });
    expect(row).toHaveTextContent('Someone no longer in the studio');
    expect(within(row).getByText('No role')).toBeInTheDocument();
  });

  it('turns_a_student_away', async () => {
    server.use(
      http.get('*/api/gateway/access-keys/all', () =>
        HttpResponse.json({ code: 'forbidden', message: 'Not allowed.' }, { status: 403 }),
      ),
    );
    renderStudio({ plugins, nav: withEntries(r0StudentNav), path: everyKeyPath });

    expect(await screen.findByText(/does not include this area of the studio/)).toBeInTheDocument();
  });
});

describe('access key rules', () => {
  it('shows_the_saved_rules_with_a_budget_box_for_every_role', async () => {
    server.use(...serveSettings().handlers);
    renderStudio({ plugins, nav: adminNav, path: rulesPath });

    const form = await screen.findByRole('form', { name: 'Access key rules' });
    expect(within(form).getByRole('textbox', { name: 'Keys per person' })).toHaveValue('5');
    expect(within(form).getByRole('textbox', { name: 'Usual key lifetime (days)' })).toHaveValue('90');
    expect(within(form).getByRole('textbox', { name: 'Longest key lifetime (days)' })).toHaveValue('180');
    expect(within(form).getByRole('textbox', { name: 'Requests a minute for each key' })).toHaveValue('60');
    expect(within(form).getByRole('textbox', { name: 'Student: tokens a day' })).toHaveValue('200000');
    expect(within(form).getByRole('textbox', { name: 'Faculty: tokens a day' })).toHaveValue('');
    expect(within(form).getByRole('textbox', { name: 'Inference only: tokens a day' })).toHaveValue('');
    expect(within(form).getByRole('switch', { name: 'Class work goes before access keys' })).toBeChecked();
    expect(within(form).getByRole('switch', { name: 'Pause student keys during restricted labs' })).toBeChecked();
  });

  it('refuses_values_outside_their_range_before_anything_is_sent', async () => {
    const served = serveSettings();
    server.use(...served.handlers);
    const { user } = renderStudio({ plugins, nav: adminNav, path: rulesPath });

    const form = await screen.findByRole('form', { name: 'Access key rules' });
    const save = within(form).getByRole('button', { name: 'Save access key rules' });
    const keys = within(form).getByRole('textbox', { name: 'Keys per person' });
    await user.clear(keys);
    await user.type(keys, '51');
    expect(within(form).getByText('Enter a whole number from 1 to 50 keys.')).toBeInTheDocument();
    expect(save).toBeDisabled();
    await user.clear(keys);
    await user.type(keys, '10');
    expect(save).toBeEnabled();

    const pace = within(form).getByRole('textbox', { name: 'Requests a minute for each key' });
    await user.clear(pace);
    await user.type(pace, '0');
    expect(within(form).getByText('Enter a whole number from 1 to 6,000 requests.')).toBeInTheDocument();
    await user.clear(pace);
    await user.type(pace, '30');

    const usual = within(form).getByRole('textbox', { name: 'Usual key lifetime (days)' });
    await user.clear(usual);
    await user.type(usual, '200');
    expect(within(form).getByText('The usual lifetime cannot be longer than the longest lifetime.')).toBeInTheDocument();
    await user.clear(usual);
    await user.type(usual, '2.5');
    expect(within(form).getByText('Enter a whole number from 1 to 365 days.')).toBeInTheDocument();
    await user.clear(usual);
    await user.type(usual, '30');

    const budget = within(form).getByRole('textbox', { name: 'Faculty: tokens a day' });
    await user.type(budget, '500');
    expect(within(form).getByText('Enter a whole number from 1,000 to 1,00,00,00,000 tokens.')).toBeInTheDocument();
    expect(save).toBeDisabled();
    expect(served.saved).toEqual([]);
  });

  it('saves_the_rules_the_role_budgets_and_both_switches', async () => {
    const served = serveSettings();
    server.use(...served.handlers);
    const { user } = renderStudio({ plugins, nav: adminNav, path: rulesPath });

    const form = await screen.findByRole('form', { name: 'Access key rules' });
    const set = async (name: string, value: string) => {
      const box = within(form).getByRole('textbox', { name });
      await user.clear(box);
      if (value !== '') {
        await user.type(box, value);
      }
    };
    await set('Keys per person', '3');
    await set('Usual key lifetime (days)', '30');
    await set('Longest key lifetime (days)', '120');
    await set('Requests a minute for each key', '20');
    await set('Student: tokens a day', '');
    await set('Faculty: tokens a day', '500000');
    await user.click(within(form).getByRole('switch', { name: 'Class work goes before access keys' }));
    await user.click(within(form).getByRole('button', { name: 'Save access key rules' }));

    expect(await screen.findByText(/Access key rules saved/)).toBeInTheDocument();
    expect(served.saved).toEqual([
      {
        default_lifetime_days: 30,
        max_lifetime_days: 120,
        keys_per_person: 3,
        requests_per_minute: 20,
        lab_priority: false,
        pause_in_restricted_labs: true,
        role_budgets: [
          { role: 'admin', daily_tokens: null },
          { role: 'faculty', daily_tokens: 500_000 },
          { role: 'student', daily_tokens: null },
          { role: 'inference_only', daily_tokens: null },
        ],
      },
    ]);
    expect(within(form).getByRole('switch', { name: 'Class work goes before access keys' })).not.toBeChecked();
    expect(within(form).getByRole('textbox', { name: 'Faculty: tokens a day' })).toHaveValue('500000');
  });

  it('shows_what_the_studio_said_when_it_refuses_the_rules', async () => {
    server.use(
      http.put('*/api/gateway/access-keys/settings', () =>
        HttpResponse.json(
          { code: 'invalid_settings', message: 'Keys per person: enter a whole number from 1 to 50 keys; 0 was entered.' },
          { status: 422 },
        ),
      ),
      ...serveSettings().handlers,
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: rulesPath });

    const form = await screen.findByRole('form', { name: 'Access key rules' });
    await user.click(within(form).getByRole('button', { name: 'Save access key rules' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('Keys per person: enter a whole number from 1 to 50 keys');
  });
});

describe('access key usage in reports', () => {
  const totals = { requests: 0, refused: 0, input_tokens: 0, output_tokens: 0 };
  const report = {
    scope: 'everyone',
    from: '2026-11-06',
    to: '2026-12-05',
    bucket: 'day',
    totals,
    series: [],
    top_people: [],
    by_model: [],
    by_source: [],
    by_role: [],
    by_batch: [],
    by_lab: [],
  };

  it('shows_usage_by_key_and_by_person_on_the_token_usage_report', async () => {
    const asked: string[] = [];
    server.use(
      http.get('*/api/gateway/usage/report', () => HttpResponse.json(report)),
      http.get('*/api/people/cohorts', () => HttpResponse.json({ cohorts: [] })),
      http.get('*/api/gateway/access-keys/usage', ({ request }) => {
        asked.push(new URL(request.url).search);
        return HttpResponse.json({
          from: '2026-11-06',
          to: '2026-12-05',
          totals: { requests: 500, refused: 4, input_tokens: 100_000, output_tokens: 40_000 },
          by_key: [
            {
              id: working.id,
              name: 'opencode on my laptop',
              user_id: ananya,
              owner: 'Ananya Rao',
              role: 'Student',
              requests: 420,
              refused: 4,
              input_tokens: 90_000,
              output_tokens: 30_000,
            },
          ],
          by_person: [
            {
              user_id: ananya,
              name: 'Ananya Rao',
              role: 'Student',
              keys: 2,
              requests: 500,
              refused: 4,
              input_tokens: 100_000,
              output_tokens: 40_000,
            },
          ],
          truncated: false,
        });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: usagePath });

    await user.click(await screen.findByRole('tab', { name: 'Access keys' }));
    const byKey = await screen.findByRole('table', { name: 'Tokens by access key' });
    const keyRow = within(byKey).getByRole('row', { name: /opencode on my laptop/ });
    expect(keyRow).toHaveTextContent('Ananya Rao');
    expect(within(keyRow).getByRole('cell', { name: '420 (4 refused)' })).toBeInTheDocument();
    expect(within(keyRow).getByRole('cell', { name: '1,20,000' })).toBeInTheDocument();
    const byPerson = screen.getByRole('table', { name: 'Access key tokens by person' });
    const personRow = within(byPerson).getByRole('row', { name: /Ananya Rao/ });
    expect(within(personRow).getByRole('cell', { name: '2' })).toBeInTheDocument();
    expect(within(personRow).getByRole('cell', { name: '1,40,000' })).toBeInTheDocument();
    expect(within(personRow).getByRole('link', { name: 'Ananya Rao' })).toHaveAttribute(
      'href',
      `/admin/usage/people/${ananya}`,
    );
    expect(screen.getByRole('link', { name: "Everyone's access keys" })).toHaveAttribute('href', everyKeyPath);
    expect(asked[0]).toMatch(/^\?from=\d{4}-\d{2}-\d{2}&to=\d{4}-\d{2}-\d{2}$/);
  });

  it('says_when_no_key_was_used_in_the_range', async () => {
    server.use(
      http.get('*/api/gateway/usage/report', () => HttpResponse.json(report)),
      http.get('*/api/people/cohorts', () => HttpResponse.json({ cohorts: [] })),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: usagePath });

    await user.click(await screen.findByRole('tab', { name: 'Access keys' }));
    expect(await screen.findAllByText('No access key was used in this range.')).toHaveLength(2);
  });
});
