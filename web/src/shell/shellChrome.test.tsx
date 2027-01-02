import { screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { serveApi } from '../mocks/handlers';
import { studentNav } from '../mocks/navigation';
import { server } from '../mocks/server';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';
import { useShellStore } from './shellStore';

function chromeStudio() {
  const labs = fixturePlugin('labs', '/labs', 'Labs');
  return renderStudio({ plugins: [homePlugin, labs.plugin], nav: studentNav });
}

afterEach(() => {
  localStorage.clear();
  useShellStore.setState({ navCollapsed: false, navOpen: false });
});

describe('shell chrome', () => {
  it('shows_how_to_reach_the_administrators_once_they_set_it', async () => {
    server.use(serveApi('/api/admin/contact', { contact: 'ailab-help@example.edu, room 214' }));
    chromeStudio();

    expect(
      await within(screen.getByRole('main')).findByText('To reach the AI Lab administrators: ailab-help@example.edu, room 214'),
    ).toBeInTheDocument();
  });

  it('shows_the_university_logo_beside_the_product_name', async () => {
    chromeStudio();

    const home = within(await screen.findByRole('navigation', { name: 'Studio' })).getByRole('link', { name: 'REVA AI Studio home' });
    expect(home.querySelector('img[alt="REVA University"]')).not.toBeNull();
    expect(home).toHaveTextContent('AI Studio');
  });

  it('keeps_the_header_outside_the_scrolling_content', async () => {
    chromeStudio();

    const banner = await screen.findByRole('banner');
    const main = screen.getByRole('main');
    const nav = screen.getByRole('navigation', { name: 'Studio' });
    expect(banner).not.toContainElement(main);
    expect(main).not.toContainElement(banner);
    expect(main).toHaveClass('overflow-y-auto');
    expect(banner.parentElement).toHaveClass('overflow-hidden');
    expect(nav.parentElement).toHaveClass('h-screen', 'overflow-hidden');
    expect(nav.parentElement).not.toBe(banner.parentElement);
  });

  it('collapses_and_expands_the_navigation', async () => {
    const { user } = chromeStudio();
    const nav = await screen.findByRole('navigation', { name: 'Studio' });

    const collapse = within(nav).getByRole('button', { name: 'Collapse navigation' });
    expect(collapse).toHaveAttribute('aria-expanded', 'true');
    await user.click(collapse);

    const expand = within(nav).getByRole('button', { name: 'Expand navigation' });
    expect(expand).toHaveAttribute('aria-expanded', 'false');
    await user.click(expand);

    expect(within(nav).getByRole('button', { name: 'Collapse navigation' })).toHaveAttribute('aria-expanded', 'true');
  });

  it('remembers_the_collapsed_state', async () => {
    const { user } = chromeStudio();
    const nav = await screen.findByRole('navigation', { name: 'Studio' });

    await user.click(within(nav).getByRole('button', { name: 'Collapse navigation' }));

    expect(JSON.parse(localStorage.getItem('studio.shell') ?? '{}')).toMatchObject({ state: { navCollapsed: true } });
  });

  it('starts_collapsed_when_the_stored_state_says_so', async () => {
    localStorage.setItem('studio.shell', JSON.stringify({ state: { navCollapsed: true }, version: 0 }));
    await useShellStore.persist.rehydrate();
    chromeStudio();

    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    expect(within(nav).getByRole('button', { name: 'Expand navigation' })).toBeInTheDocument();
  });

  it('keeps_every_item_named_and_hinted_when_collapsed', async () => {
    const { user } = chromeStudio();
    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await user.click(within(nav).getByRole('button', { name: 'Collapse navigation' }));

    for (const name of ['Home', 'My labs']) {
      expect(within(nav).getByRole('link', { name })).toHaveAttribute('title', name);
    }
  });
});
