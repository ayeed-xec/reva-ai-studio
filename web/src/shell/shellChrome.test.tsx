import { screen, within } from '@testing-library/react';
import { afterEach, describe, expect, it } from 'vitest';
import { studentNav } from '../mocks/navigation';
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
  it('shows_the_university_logo_beside_the_product_name', async () => {
    chromeStudio();

    const banner = await screen.findByRole('banner');
    expect(within(banner).getByRole('img', { name: 'REVA University' })).toBeInTheDocument();
    expect(within(banner).getByText('AI Studio')).toBeInTheDocument();
  });

  it('keeps_the_header_outside_the_scrolling_content', async () => {
    chromeStudio();

    const banner = await screen.findByRole('banner');
    const main = screen.getByRole('main');
    const nav = screen.getByRole('navigation', { name: 'Studio' });
    expect(banner).not.toContainElement(main);
    expect(main).not.toContainElement(banner);
    expect(main).toHaveClass('overflow-y-auto');
    expect(banner.parentElement).toHaveClass('h-screen', 'overflow-hidden');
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

    for (const name of ['Home', 'Labs']) {
      expect(within(nav).getByRole('link', { name })).toHaveAttribute('title', name);
    }
  });
});
