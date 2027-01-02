import { useQuery } from '@tanstack/react-query';
import { screen } from '@testing-library/react';
import { expect, it } from 'vitest';
import { StudioApiError } from '../api/client';
import { homePlugin } from '../plugins/home';
import { renderStudio } from '../test/renderStudio';
import type { StudioPlugin } from './plugin';
import { QueryStatus } from './QueryStatus';

let answer: () => Promise<string> = () => Promise.resolve('The list');

function Page() {
  const query = useQuery({ queryKey: ['test', 'list'], queryFn: () => answer() });
  return (
    <>
      <button type="button" onClick={() => void query.refetch()}>Refresh</button>
      <QueryStatus query={query} loading="Loading" failure="The list could not be loaded">
        {(text) => <p>{text}</p>}
      </QueryStatus>
    </>
  );
}

const page: StudioPlugin = { id: 'labs', routes: [{ path: 'labs', element: <Page /> }], nav: [{ path: '/labs', icon: 'flask' }] };

const nav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [{ title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }, { plugin: 'labs', path: '/labs', label: 'Labs' }] }],
};

it('keeps_what_was_loaded_when_a_refresh_fails_but_not_when_access_is_taken_away', async () => {
  answer = () => Promise.resolve('The list');
  const { user } = renderStudio({ plugins: [homePlugin, page], nav, path: '/labs' });
  expect(await screen.findByText('The list')).toBeInTheDocument();

  answer = () => Promise.reject(new StudioApiError(500, 'down'));
  await user.click(screen.getByRole('button', { name: 'Refresh' }));
  expect(await screen.findByText(/latest changes could not be loaded/)).toBeInTheDocument();
  expect(screen.getByText('The list')).toBeInTheDocument();

  answer = () => Promise.reject(new StudioApiError(403, 'no'));
  await user.click(screen.getByRole('button', { name: 'Refresh' }));
  expect(await screen.findByText('You do not have access to this page')).toBeInTheDocument();
  expect(screen.queryByText('The list')).not.toBeInTheDocument();
});
