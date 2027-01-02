import { screen, within } from '@testing-library/react';
import { useState } from 'react';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../api/client';
import { homePlugin } from '../plugins/home';
import { renderStudio } from '../test/renderStudio';
import type { StudioPlugin } from './plugin';
import { useUnsaved } from './unsaved';

function Form() {
  const [text, setText] = useState('');
  useUnsaved(text !== '');
  return (
    <>
      <h1>Form page</h1>
      <input aria-label="Name" value={text} onChange={(event) => { setText(event.target.value); }} />
      <button type="button" onClick={() => { setText(''); }}>Save</button>
    </>
  );
}

const form: StudioPlugin = {
  id: 'labs',
  routes: [{ path: 'labs', element: <Form /> }],
  nav: [{ path: '/labs', icon: 'flask' }],
};

const nav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [
    {
      title: null,
      entries: [
        { plugin: 'home', path: '/', label: 'Home' },
        { plugin: 'labs', path: '/labs', label: 'Labs' },
      ],
    },
  ],
};

async function leave() {
  const studio = renderStudio({ plugins: [homePlugin, form], nav, path: '/labs' });
  const menu = within(await screen.findByRole('navigation', { name: 'Studio' }));
  await studio.user.type(await screen.findByLabelText('Name'), 'x');
  return { ...studio, home: () => studio.user.click(menu.getByRole('link', { name: 'Home' })) };
}

describe('leaving a page with unsaved changes', () => {
  it('asks_first_and_keeps_what_was_typed', async () => {
    const { user, router, home } = await leave();
    await home();
    await user.click(screen.getByRole('button', { name: 'Stay on this page' }));
    expect(router.state.location.pathname).toBe('/labs');
    expect(screen.getByLabelText('Name')).toHaveValue('x');

    await home();
    await user.click(screen.getByRole('button', { name: 'Leave without saving' }));
    expect(router.state.location.pathname).toBe('/');
    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' })).toBeInTheDocument();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('lets_people_go_once_the_page_is_saved', async () => {
    const { user, router, home } = await leave();
    await user.click(screen.getByRole('button', { name: 'Save' }));
    await home();
    expect(router.state.location.pathname).toBe('/');
  });
});
