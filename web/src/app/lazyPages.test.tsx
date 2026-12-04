import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { studentNav } from '../mocks/navigation';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';

function studentStudio(path: string) {
  const labs = fixturePlugin('labs', '/labs', 'Labs');
  const monitoring = fixturePlugin('monitoring', '/admin/monitoring', 'Monitoring');
  const rendered = renderStudio({
    plugins: [homePlugin, labs.plugin, monitoring.plugin],
    nav: studentNav,
    path,
  });
  return { ...rendered, labs, monitoring };
}

describe('lazy plugin pages', () => {
  it('student_session_never_downloads_admin_pages', async () => {
    const { user, labs, monitoring } = studentStudio('/');

    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await user.click(await within(nav).findByRole('link', { name: 'My labs' }));
    await screen.findByRole('heading', { level: 1, name: 'Labs' });
    await user.click(within(nav).getByRole('link', { name: 'Home' }));
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });

    expect(labs.loadPage).toHaveBeenCalledTimes(1);
    expect(monitoring.loadPage).not.toHaveBeenCalled();
  });

  it('student_opening_an_admin_address_is_denied_without_downloading_it', async () => {
    const { monitoring } = studentStudio('/admin/monitoring');

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(monitoring.loadPage).not.toHaveBeenCalled();
  });

  it('page_is_downloaded_only_when_first_opened', async () => {
    const { labs } = studentStudio('/');

    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });

    expect(labs.loadPage).not.toHaveBeenCalled();
  });
});
