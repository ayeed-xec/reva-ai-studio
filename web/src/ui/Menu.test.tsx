import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { MemoryRouter } from 'react-router';
import { describe, expect, it, vi } from 'vitest';
import { MenuButton } from './Menu';

function renderMenu(onSave = vi.fn(), onExport = vi.fn()) {
  render(
    <MemoryRouter>
      <MenuButton
        label="More"
        items={[
          { label: 'Save', onSelect: onSave },
          { label: 'Export', onSelect: onExport, disabled: true },
          { kind: 'link', label: 'My account', to: '/account' },
        ]}
      />
      <button type="button">Outside</button>
    </MemoryRouter>,
  );
  return { user: userEvent.setup(), onSave, onExport };
}

describe('MenuButton', () => {
  it('opens_a_menu_and_runs_the_chosen_item', async () => {
    const { user, onSave } = renderMenu();
    const button = screen.getByRole('button', { name: 'More' });
    expect(button).toHaveAttribute('aria-haspopup', 'menu');
    expect(button).toHaveAttribute('aria-expanded', 'false');

    await user.click(button);
    expect(button).toHaveAttribute('aria-expanded', 'true');
    expect(screen.getByRole('menu', { name: 'More' })).toBeInTheDocument();
    expect(screen.getByRole('menuitem', { name: 'Save' })).toHaveFocus();
    await user.click(screen.getByRole('menuitem', { name: 'Save' }));

    expect(onSave).toHaveBeenCalledOnce();
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(button).toHaveFocus();
  });

  it('moves_with_arrow_keys_and_closes_on_escape', async () => {
    const { user } = renderMenu();
    screen.getByRole('button', { name: 'More' }).focus();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('menuitem', { name: 'Save' })).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('menuitem', { name: 'Export' })).toHaveFocus();
    await user.keyboard('{End}');
    expect(screen.getByRole('menuitem', { name: 'My account' })).toHaveFocus();
    await user.keyboard('{ArrowDown}');
    expect(screen.getByRole('menuitem', { name: 'Save' })).toHaveFocus();
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'More' })).toHaveFocus();
  });

  it('does_not_run_a_disabled_item_and_closes_on_an_outside_click', async () => {
    const { user, onExport } = renderMenu();
    await user.click(screen.getByRole('button', { name: 'More' }));
    const exportItem = screen.getByRole('menuitem', { name: 'Export' });
    expect(exportItem).toHaveAttribute('aria-disabled', 'true');
    await user.click(exportItem);
    expect(onExport).not.toHaveBeenCalled();
    expect(screen.getByRole('menu')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Outside' }));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('closes_on_tab_and_moves_on_to_the_element_after_the_trigger', async () => {
    const { user } = renderMenu();
    await user.click(screen.getByRole('button', { name: 'More' }));
    expect(screen.getByRole('menuitem', { name: 'Save' })).toHaveFocus();
    await user.tab();
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Outside' })).toHaveFocus();
  });

  it('opens_on_arrow_up_with_the_last_item_focused', async () => {
    const { user } = renderMenu();
    screen.getByRole('button', { name: 'More' }).focus();
    await user.keyboard('{ArrowUp}');
    expect(screen.getByRole('menuitem', { name: 'My account' })).toHaveFocus();
  });
});
