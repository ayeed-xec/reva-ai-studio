import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins as livePlugins } from '..';
import { extensionsPlugin } from '.';

const plugins = [...livePlugins, extensionsPlugin];
import {
  addonsAdminNav,
  addonsStudentNav,
  approval,
  extensionsHandlers,
  helloOn,
  helloPage,
  waitingHello,
} from './extensions.fixtures';

beforeEach(() => {
  server.use(...extensionsHandlers);
});

describe('managing add-ons', () => {
  it('adds_reviews_and_approves_an_add_on_then_shows_its_credentials_once', async () => {
    const installs: unknown[] = [];
    const approvals: unknown[] = [];
    let installed = false;
    server.use(
      http.get('*/api/extensions/installations', () =>
        HttpResponse.json({ installations: installed ? [helloOn] : [] }),
      ),
      http.post('*/api/extensions/installations', async ({ request }) => {
        installs.push(await request.json());
        return HttpResponse.json(waitingHello, { status: 201 });
      }),
      http.post(`*/api/extensions/installations/${waitingHello.id}/approval`, async ({ request }) => {
        approvals.push(await request.json());
        installed = true;
        return HttpResponse.json(approval);
      }),
    );
    const { user } = renderStudio({ plugins, nav: addonsAdminNav, path: '/admin/addons' });

    await screen.findByRole('heading', { name: 'No add-ons yet' });
    await user.click(screen.getByRole('button', { name: 'Add an add-on' }));
    const form = screen.getByRole('form', { name: 'Add an add-on' });
    await user.type(within(form).getByRole('textbox', { name: 'Add-on address' }), 'http://127.0.0.1:8801/plugin.json');
    await user.click(within(form).getByRole('button', { name: 'Continue' }));

    const review = await screen.findByRole('form', { name: 'Review Hello from Python' });
    expect(within(screen.getByRole('list', { name: 'Steps' })).getByText('2 Review what it asks for')).toHaveAttribute(
      'aria-current',
      'step',
    );
    await user.click(within(review).getByRole('checkbox', { name: "See people's names and email addresses" }));
    await user.click(within(review).getByRole('button', { name: 'Approve and turn on' }));

    expect(await screen.findByText('fixture-access-key')).toBeInTheDocument();
    expect(screen.getByText('fixture-signing-secret')).toBeInTheDocument();
    expect(screen.getByText(/shown once/)).toBeInTheDocument();
    expect(installs).toEqual([{ manifest_url: 'http://127.0.0.1:8801/plugin.json' }]);
    expect(approvals).toEqual([{ permissions: ['shell.navigate'] }]);

    await user.click(screen.getByRole('button', { name: 'I have copied them' }));

    expect(screen.queryByText('fixture-access-key')).not.toBeInTheDocument();
    expect(await screen.findByRole('heading', { name: 'Hello from Python 1.0.0' })).toBeInTheDocument();
  });

  it('turns_an_add_on_off', async () => {
    const turnedOff: string[] = [];
    server.use(
      http.post(`*/api/extensions/installations/${helloOn.id}/turn-off`, () => {
        turnedOff.push(helloOn.id);
        return HttpResponse.json({ ...helloOn, state: 'off' });
      }),
    );
    const { user } = renderStudio({ plugins, nav: addonsAdminNav, path: '/admin/addons' });

    const panel = await screen.findByRole('region', { name: 'Hello from Python 1.0.0' });
    expect(within(panel).getByText('On')).toBeInTheDocument();
    expect(within(panel).getByText(/Health: Responding/)).toBeInTheDocument();
    await user.click(within(panel).getByRole('button', { name: 'Turn off' }));

    expect(await screen.findByText('Turned off Hello from Python.')).toBeInTheDocument();
    expect(turnedOff).toEqual([helloOn.id]);
  });

  it('removes_an_add_on_only_after_confirming', async () => {
    const removed: string[] = [];
    server.use(
      http.delete(`*/api/extensions/installations/${helloOn.id}`, () => {
        removed.push(helloOn.id);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: addonsAdminNav, path: '/admin/addons' });

    const panel = await screen.findByRole('region', { name: 'Hello from Python 1.0.0' });
    await user.click(within(panel).getByRole('button', { name: 'Remove' }));
    const dialog = screen.getByRole('dialog', { name: 'Remove Hello from Python?' });
    expect(dialog).toHaveTextContent('This cannot be undone.');
    expect(removed).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Remove add-on' }));

    expect(await screen.findByText('Removed Hello from Python.')).toBeInTheDocument();
    expect(removed).toEqual([helloOn.id]);
  });

  it('shows_recent_calls_with_who_made_them', async () => {
    const { user } = renderStudio({ plugins, nav: addonsAdminNav, path: '/admin/addons' });

    const panel = await screen.findByRole('region', { name: 'Hello from Python 1.0.0' });
    await user.click(within(panel).getByRole('button', { name: 'Recent calls' }));

    const table = await within(panel).findByRole('table', { name: 'Recent calls to Hello from Python' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows[0]).toHaveTextContent('GET /api/ext/hellopy/greeting');
    expect(rows[1]).toHaveTextContent('The add-on itself');
  });

  it('says_why_an_add_on_could_not_be_added', async () => {
    server.use(
      http.post('*/api/extensions/installations', () =>
        HttpResponse.json(
          { code: 'manifest_unreachable', message: 'Nothing answered at that address. Check that the add-on is running.' },
          { status: 502 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: addonsAdminNav, path: '/admin/addons' });

    await user.click(await screen.findByRole('button', { name: 'Add an add-on' }));
    const form = screen.getByRole('form', { name: 'Add an add-on' });
    await user.type(within(form).getByRole('textbox', { name: 'Add-on address' }), 'http://127.0.0.1:9/plugin.json');
    await user.click(within(form).getByRole('button', { name: 'Continue' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('Nothing answered at that address.');
  });
});

describe('add-on pages', () => {
  it('lists_the_pages_a_person_may_open', async () => {
    renderStudio({ plugins, nav: addonsStudentNav, path: '/addons' });

    expect(await screen.findByRole('link', { name: 'Hello' })).toHaveAttribute('href', '/addons/hellopy/hello');
  });

  it('says_who_to_ask_when_no_add_on_is_available', async () => {
    server.use(http.get('*/api/extensions/pages', () => HttpResponse.json({ pages: [] })));
    renderStudio({ plugins, nav: addonsStudentNav, path: '/addons' });

    expect(await screen.findByRole('heading', { name: 'No add-ons are available to you yet' })).toBeInTheDocument();
  });

  it('shows_a_page_in_a_sandbox_without_the_studio_session', async () => {
    renderStudio({ plugins, nav: addonsStudentNav, path: `/addons/${helloPage.extension_id}${helloPage.path}` });

    const frame = await screen.findByTitle('Hello');
    expect(frame).toHaveAttribute('src', '/api/ext/hellopy/hello');
    expect(frame.getAttribute('sandbox')?.split(' ')).toEqual([
      'allow-scripts',
      'allow-forms',
      'allow-popups',
      'allow-popups-to-escape-sandbox',
    ]);
  });
});

describe('faculty adding add-ons', () => {
  const facultyMe = (permissions: string[]) =>
    serveApi('/api/auth/me', {
      id: '0190c4a2-2222-7000-8000-000000000002',
      display_name: 'Meera Iyer',
      roles: ['Faculty'],
      permissions,
      everywhere: permissions,
      labs: [],
      batches: [],
    });

  it('offers_faculty_the_form_only_when_the_rules_let_them', async () => {
    server.use(facultyMe(['shell.navigate']));
    renderStudio({ plugins, nav: addonsStudentNav, path: '/addons' });

    expect(await screen.findByRole('link', { name: 'Hello' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Add an add-on for your classes' })).not.toBeInTheDocument();
  });

  it('tells_faculty_an_add_on_waits_for_approval', async () => {
    const sent: unknown[] = [];
    server.use(
      facultyMe(['shell.navigate', 'extensions.install']),
      http.post('*/api/extensions/faculty-installations', async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json({ installation: waitingHello, credentials: null }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: addonsStudentNav, path: '/addons' });

    await user.click(await screen.findByRole('button', { name: 'Add an add-on for your classes' }));
    const form = screen.getByRole('form', { name: 'Add an add-on for your classes' });
    await user.type(within(form).getByRole('textbox', { name: 'Add-on address' }), 'http://127.0.0.1:8801/plugin.json');
    await user.click(within(form).getByRole('button', { name: 'Add it' }));

    expect(await screen.findByRole('heading', { name: 'Hello from Python is waiting for approval' })).toBeInTheDocument();
    expect(sent).toEqual([{ manifest_url: 'http://127.0.0.1:8801/plugin.json' }]);
  });

  it('shows_the_credentials_once_when_no_approval_is_needed', async () => {
    server.use(
      facultyMe(['shell.navigate', 'extensions.install']),
      http.post('*/api/extensions/faculty-installations', () => HttpResponse.json(approval, { status: 201 })),
    );
    const { user } = renderStudio({ plugins, nav: addonsStudentNav, path: '/addons' });

    await user.click(await screen.findByRole('button', { name: 'Add an add-on for your classes' }));
    const form = screen.getByRole('form', { name: 'Add an add-on for your classes' });
    await user.type(within(form).getByRole('textbox', { name: 'Add-on address' }), 'http://127.0.0.1:8801/plugin.json');
    await user.click(within(form).getByRole('button', { name: 'Add it' }));

    expect(await screen.findByText('fixture-access-key')).toBeInTheDocument();
  });

  it('says_why_faculty_cannot_add_one', async () => {
    server.use(
      facultyMe(['shell.navigate', 'extensions.install']),
      http.post('*/api/extensions/faculty-installations', () =>
        HttpResponse.json(
          { code: 'addons_admins_only', message: 'Only administrators add add-ons in this studio. Ask an administrator to add it for you.' },
          { status: 403 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: addonsStudentNav, path: '/addons' });

    await user.click(await screen.findByRole('button', { name: 'Add an add-on for your classes' }));
    const form = screen.getByRole('form', { name: 'Add an add-on for your classes' });
    await user.type(within(form).getByRole('textbox', { name: 'Add-on address' }), 'http://127.0.0.1:8801/plugin.json');
    await user.click(within(form).getByRole('button', { name: 'Add it' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('Ask an administrator to add it for you.');
  });
});
