import userEvent from '@testing-library/user-event';
import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { http, HttpResponse } from 'msw';
import { failShellNav, serveApi } from '../mocks/handlers';
import { adminNav, studentNav } from '../mocks/navigation';
import { server } from '../mocks/server';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';

describe('shell', () => {
  it('shows_loading_until_navigation_arrives', async () => {
    renderStudio({ plugins: [homePlugin], nav: studentNav });

    expect(within(screen.getByRole('main')).getByRole('status')).toHaveTextContent('Loading your workspace');
    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' })).toBeInTheDocument();
  });

  it('shows_the_signed_in_person_and_their_role_names', async () => {
    renderStudio({ plugins: [homePlugin], nav: adminNav });

    const banner = await screen.findByRole('banner');
    expect(await within(banner).findByText('Lakshmi Anand')).toBeInTheDocument();
    await userEvent.setup().click(within(banner).getByRole('button', { name: /Account menu/ }));
    expect(within(screen.getByRole('menu')).getByText('Admin')).toBeInTheDocument();
  });

  it('groups_advanced_admin_links_under_their_own_title', async () => {
    const access = fixturePlugin('access', '/admin/access', 'Role permissions');
    const cluster = fixturePlugin('clusterops', '/clusterops', 'Cluster console');
    const nav = {
      ...adminNav,
      sections: [
        ...adminNav.sections,
        {
          title: 'Advanced',
          entries: [
            { plugin: 'access', path: '/admin/access', label: 'Role permissions' },
            { plugin: 'clusterops', path: '/clusterops', label: 'Cluster console' },
          ],
        },
      ],
    };
    renderStudio({ plugins: [homePlugin, access.plugin, cluster.plugin], nav });

    const advanced = await screen.findByRole('list', { name: 'Advanced' });
    expect(within(advanced).getAllByRole('link').map((link) => link.textContent)).toEqual([
      'Cluster console',
      'Role permissions',
    ]);
  });

  it('asks_a_signed_out_person_to_sign_in', async () => {
    server.use(failShellNav(401, 'no session'));
    renderStudio({ plugins: [homePlugin] });

    const form = await screen.findByRole('form', { name: 'Sign in' });
    expect(within(form).getByLabelText('Username')).toBeInTheDocument();
    expect(within(form).getByLabelText('Password')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /Account menu/ })).not.toBeInTheDocument();
  });

  it('says_a_person_who_signs_out_is_signed_out_and_returns_them_home', async () => {
    const { user, router } = renderStudio({ plugins: [homePlugin], path: '/models' });

    await user.click(await screen.findByRole('button', { name: /Account menu/ }));
    await user.click(screen.getByRole('menuitem', { name: 'Sign out' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'You are signed out' })).toBeInTheDocument();
    expect(document.title).toBe('Sign in · REVA AI Studio');
    expect(router.state.location.pathname).toBe('/');
  });

  it('titles_the_sign_in_page_for_the_browser_tab', async () => {
    server.use(failShellNav(401, 'no session'));
    renderStudio({ plugins: [homePlugin] });

    expect(await screen.findByRole('heading', { level: 1, name: 'Sign in to REVA AI Studio' })).toBeInTheDocument();
    expect(document.title).toBe('Sign in · REVA AI Studio');
  });

  it('signs_out_and_back_in_with_a_local_account', async () => {
    const { user } = renderStudio({ plugins: [homePlugin] });

    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });
    await user.click(screen.getByRole('button', { name: /Account menu/ }));
    await user.click(screen.getByRole('menuitem', { name: 'Sign out' }));
    const form = await screen.findByRole('form', { name: 'Sign in' });
    await user.type(within(form).getByLabelText('Username'), 'aarav.sharma');
    await user.type(within(form).getByLabelText('Password'), 'correct horse battery');
    await user.click(within(form).getByRole('button', { name: 'Sign in' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' })).toBeInTheDocument();
  });

  it('shows_why_a_sign_in_was_refused', async () => {
    server.use(
      failShellNav(401, 'no session'),
      http.post('*/api/auth/local/sign-in', () =>
        HttpResponse.json({ error: 'The username or password is wrong.' }, { status: 401 }),
      ),
    );
    const { user } = renderStudio({ plugins: [homePlugin] });

    const form = await screen.findByRole('form', { name: 'Sign in' });
    await user.type(within(form).getByLabelText('Username'), 'aarav.sharma');
    await user.type(within(form).getByLabelText('Password'), 'not the password');
    await user.click(within(form).getByRole('button', { name: 'Sign in' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('The username or password is wrong.');
    expect(within(form).getByLabelText('Password')).toHaveAttribute('aria-invalid', 'true');
  });

  it('shows_and_hides_the_password', async () => {
    server.use(failShellNav(401, 'no session'));
    const { user } = renderStudio({ plugins: [homePlugin] });

    const form = await screen.findByRole('form', { name: 'Sign in' });
    const password = within(form).getByLabelText('Password');
    expect(password).toHaveAttribute('type', 'password');
    await user.click(within(form).getByRole('button', { name: 'Show' }));
    expect(password).toHaveAttribute('type', 'text');
    expect(within(form).getByRole('button', { name: 'Hide' })).toHaveAttribute('aria-pressed', 'true');
    await user.click(within(form).getByRole('button', { name: 'Hide' }));
    expect(password).toHaveAttribute('type', 'password');
  });

  it('sends_reva_accounts_to_the_university_sign_in', async () => {
    server.use(
      failShellNav(401, 'no session'),
      serveApi('/api/auth/sign-in-method', { method: 'oidc', emergency: false }),
    );
    renderStudio({ plugins: [homePlugin] });

    expect(await screen.findByRole('link', { name: 'Sign in with your REVA account' })).toHaveAttribute(
      'href',
      '/api/auth/oidc/start',
    );
    expect(screen.queryByText('Administrator password sign-in')).not.toBeInTheDocument();
  });

  it('keeps_a_password_sign_in_for_the_emergency_administrator', async () => {
    server.use(
      failShellNav(401, 'no session'),
      serveApi('/api/auth/sign-in-method', { method: 'oidc', emergency: true }),
    );
    const { user } = renderStudio({ plugins: [homePlugin] });

    await user.click(await screen.findByText('Administrator password sign-in'));

    expect(screen.getByRole('link', { name: 'Sign in with your REVA account' })).toBeInTheDocument();
    expect(screen.getByRole('form', { name: 'Sign in' })).toBeVisible();
  });

  it('says_only_the_emergency_administrator_can_sign_in_when_single_sign_on_failed_to_start', async () => {
    server.use(
      failShellNav(401, 'no session'),
      serveApi('/api/auth/sign-in-method', { method: 'emergency_only', emergency: true }),
    );
    renderStudio({ plugins: [homePlugin] });

    expect(await screen.findByRole('alert')).toHaveTextContent('Only the emergency administrator can sign in');
    expect(screen.getByRole('form', { name: 'Sign in' })).toBeVisible();
    expect(screen.queryByRole('link', { name: 'Sign in with your REVA account' })).not.toBeInTheDocument();
  });

  it('offers_retry_when_the_server_fails_and_recovers_on_retry', async () => {
    server.use(failShellNav(503, 'starting'));
    const { user } = renderStudio({ plugins: [homePlugin] });

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('status 503');

    server.resetHandlers();
    await user.click(within(alert).getByRole('button', { name: 'Try again' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' })).toBeInTheDocument();
  });

  it('shows_not_found_for_an_unknown_address', async () => {
    renderStudio({ plugins: [homePlugin], nav: studentNav, path: '/no-such-page' });

    expect(await screen.findByRole('heading', { name: 'There is no page at this address' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Go to home' })).toHaveAttribute('href', '/');
  });
});
