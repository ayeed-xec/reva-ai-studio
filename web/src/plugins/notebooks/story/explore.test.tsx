import { render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { expect, it, vi } from 'vitest';
import { Explore } from './Explore';
import type { ExploreCell } from './format';

const cell: ExploreCell = {
  kind: 'explore',
  id: 'x',
  chapter: 'one',
  source: '',
  title: 'Try both recipes',
  function: 'rails',
  unit: 'items',
  labels: ['a', 'b'],
  controls: [
    {
      name: 'recipe',
      label: 'Grouped by',
      value: 'shape',
      choices: [
        { value: 'shape', label: 'Shape only' },
        { value: 'dots', label: 'As photographed' },
      ],
    },
    {
      name: 'rail',
      label: 'Rail',
      value: 0,
      choices: [
        { value: 0, label: 'First' },
        { value: 1, label: 'Second' },
      ],
    },
  ],
};

it('passes_text_choices_as_text_and_number_choices_as_numbers', async () => {
  const call = vi.fn(() => Promise.resolve([1, 2]));
  const user = userEvent.setup();
  render(<Explore cell={cell} call={call} />);

  await user.click(screen.getByRole('button', { name: 'Ask my model' }));
  await screen.findByRole('img');
  expect(call).toHaveBeenLastCalledWith({ recipe: 'shape', rail: 0 });
  await user.click(screen.getByRole('radio', { name: 'As photographed' }));
  await user.click(screen.getByRole('radio', { name: 'Second' }));
  await vi.waitFor(() => {
    expect(call).toHaveBeenLastCalledWith({ recipe: 'dots', rail: 1 });
  });
});
