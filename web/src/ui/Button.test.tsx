import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { describe, expect, it, vi } from 'vitest';
import { Button } from './Button';

describe('Button', () => {
  it('keeps_its_name_while_busy_and_ignores_clicks', async () => {
    const user = userEvent.setup();
    const clicked = vi.fn();
    render(
      <Button variant="primary" busy onClick={clicked}>
        Save
      </Button>,
    );
    const button = screen.getByRole('button', { name: 'Save' });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute('aria-busy', 'true');
    await user.click(button);
    expect(clicked).not.toHaveBeenCalled();
  });

  it('is_a_plain_button_with_a_size_and_variant_by_default', () => {
    render(
      <Button size="sm" variant="ghost">
        Later
      </Button>,
    );
    const button = screen.getByRole('button', { name: 'Later' });
    expect(button).toHaveAttribute('type', 'button');
    expect(button).not.toHaveAttribute('aria-busy');
    expect(button.className).toContain('h-7');
    expect(button.className).toContain('border-transparent');
  });
});
