import { render } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { useRef } from 'react';
import { beforeEach, describe, expect, it } from 'vitest';
import { useShellStore } from './shellStore';
import { useCloseNavOnEscape } from './useCloseNavOnEscape';

function WithNullRef() {
  useCloseNavOnEscape(null);
  return null;
}

function WithEmptyRef() {
  const ref = useRef<HTMLButtonElement>(null);
  useCloseNavOnEscape(ref);
  return null;
}

describe('useCloseNavOnEscape', () => {
  beforeEach(() => {
    useShellStore.setState({ navOpen: true });
  });

  it('closes_the_nav_when_the_ref_is_null', async () => {
    render(<WithNullRef />);
    await userEvent.setup().keyboard('{Escape}');
    expect(useShellStore.getState().navOpen).toBe(false);
  });

  it('closes_the_nav_when_the_ref_points_at_nothing', async () => {
    render(<WithEmptyRef />);
    await userEvent.setup().keyboard('{Escape}');
    expect(useShellStore.getState().navOpen).toBe(false);
  });
});
