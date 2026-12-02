import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { failShellNav } from '../mocks/handlers';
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

  it('shows_the_signed_in_person_and_persona', async () => {
    renderStudio({ plugins: [homePlugin], nav: adminNav });

    const banner = await screen.findByRole('banner');
    expect(await within(banner).findByText('Lakshmi Anand')).toBeInTheDocument();
    expect(within(banner).getByText('Admin')).toBeInTheDocument();
  });

  it('groups_nav_links_under_their_section_titles', async () => {
    const labs = fixturePlugin('labs', '/labs', 'Labs');
    const submissions = fixturePlugin('grading', '/submissions', 'Submissions');
    renderStudio({ plugins: [homePlugin, labs.plugin, submissions.plugin], nav: studentNav });

    const learn = await screen.findByRole('list', { name: 'Learn' });
    expect(within(learn).getAllByRole('link').map((link) => link.textContent)).toEqual(['Labs', 'Submissions']);
  });

  it('tells_a_signed_out_person_to_sign_in_again', async () => {
    server.use(failShellNav(401, 'no session'));
    renderStudio({ plugins: [homePlugin] });

    const alert = await screen.findByRole('alert');
    expect(within(alert).getByRole('heading', { name: 'You are signed out' })).toBeInTheDocument();
    expect(alert).toHaveTextContent('Reload the page to sign in again with your REVA account');
    expect(within(alert).getByRole('button', { name: 'Reload page' })).toBeInTheDocument();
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
