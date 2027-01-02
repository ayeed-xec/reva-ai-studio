import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { studentNav } from '../mocks/navigation';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';

function keyboardStudio() {
  const labs = fixturePlugin('labs', '/labs', 'Labs');
  return renderStudio({ plugins: [homePlugin, labs.plugin], nav: studentNav });
}

describe('keyboard navigation of the shell', () => {
  it('first_tab_reaches_skip_link_which_moves_focus_to_content', async () => {
    const { user } = keyboardStudio();
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });

    await user.tab();
    expect(screen.getByRole('link', { name: 'Skip to content' })).toHaveFocus();

    await user.keyboard('{Enter}');
    expect(screen.getByRole('main')).toHaveFocus();
  });

  it('tab_order_runs_through_the_sidebar_then_the_top_bar', async () => {
    const { user } = keyboardStudio();
    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });

    const expected = [
      screen.getByRole('link', { name: 'Skip to content' }),
      within(nav).getByRole('link', { name: 'REVA AI Studio home' }),
      within(nav).getByRole('button', { name: 'Collapse navigation' }),
      within(nav).getByRole('button', { name: 'Search' }),
      within(nav).getByRole('link', { name: 'Home' }),
      within(nav).getByRole('link', { name: 'My labs' }),
      screen.getByRole('button', { name: 'Navigation menu' }),
      screen.getByRole('button', { name: /Account menu/ }),
    ];
    for (const element of expected) {
      await user.tab();
      expect(element).toHaveFocus();
    }
  });

  it('enter_on_a_nav_link_opens_the_page_and_focuses_its_content', async () => {
    const { user } = keyboardStudio();
    const nav = await screen.findByRole('navigation', { name: 'Studio' });
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });

    within(nav).getByRole('link', { name: 'My labs' }).focus();
    await user.keyboard('{Enter}');

    expect(await screen.findByRole('heading', { level: 1, name: 'Labs' })).toBeInTheDocument();
    expect(screen.getByRole('main')).toHaveFocus();
    expect(within(nav).getByRole('link', { name: 'My labs' })).toHaveAttribute('aria-current', 'page');
  });

  it('escape_closes_the_navigation_menu_and_returns_focus_to_its_button', async () => {
    const { user } = keyboardStudio();
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });
    const menu = screen.getByRole('button', { name: 'Navigation menu' });

    menu.focus();
    await user.keyboard('{Enter}');
    expect(menu).toHaveAttribute('aria-expanded', 'true');

    await user.tab();
    await user.keyboard('{Escape}');
    expect(menu).toHaveAttribute('aria-expanded', 'false');
    expect(menu).toHaveFocus();
  });
});
