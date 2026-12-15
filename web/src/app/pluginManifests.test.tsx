import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../api/client';
import { plugins } from '../plugins';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';

const navWithReports: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Teaching', entries: [{ plugin: 'reports', path: '/teaching/usage', label: 'Batch usage' }] },
  ],
};

describe('plugin manifests', () => {
  it('adding_a_manifest_adds_its_nav_item_and_page', async () => {
    const reports = fixturePlugin('reports', '/teaching/usage', 'Batch usage');
    const { user } = renderStudio({ plugins: [homePlugin, reports.plugin], nav: navWithReports });

    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await user.click(await within(nav).findByRole('link', { name: 'Reports' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Batch usage' })).toBeInTheDocument();
    expect(within(nav).getByRole('link', { name: 'Reports' })).toHaveAttribute('aria-current', 'page');
  });

  it('server_entry_without_a_manifest_shows_no_link', async () => {
    renderStudio({ plugins: [homePlugin], nav: navWithReports });

    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Priya' });

    expect(within(nav).getByRole('link', { name: 'Home' })).toBeInTheDocument();
    expect(within(nav).queryByRole('link', { name: 'Reports' })).not.toBeInTheDocument();
    expect(within(nav).queryByText('Teaching')).not.toBeInTheDocument();
  });

  it('manifest_without_a_server_entry_shows_no_link', async () => {
    const reports = fixturePlugin('reports', '/teaching/usage', 'Batch usage');
    const homeOnly: ShellNav = { ...navWithReports, sections: navWithReports.sections.slice(0, 1) };
    renderStudio({ plugins: [homePlugin, reports.plugin], nav: homeOnly });

    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Priya' });

    expect(within(nav).queryByRole('link', { name: 'Reports' })).not.toBeInTheDocument();
  });

  it('gives_every_menu_link_its_own_icon', () => {
    const icons = plugins.flatMap((plugin) => plugin.nav.map((item) => item.icon));

    expect(icons.filter((icon, index) => icons.indexOf(icon) !== index)).toEqual([]);
  });
});
