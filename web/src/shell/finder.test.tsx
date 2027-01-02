import { screen, waitFor, within } from '@testing-library/react';
import { beforeAll, describe, expect, it } from 'vitest';
import { StudioApiError, type ShellNav } from '../api/client';
import { failShellNav, serveApi, serveShellNav } from '../mocks/handlers';
import { server } from '../mocks/server';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';
import { matching } from './Finder';
import { onMac } from './useFinderKey';

const nav: ShellNav = {
  person: { display_name: 'Lakshmi Anand', roles: ['Admin'] },
  sections: [
    {
      title: null,
      entries: [
        { plugin: 'home', path: '/', label: 'Home' },
        { plugin: 'admin', path: '/admin/settings/sign-in', label: 'Sign-in' },
        { plugin: 'people', path: '/admin/users', label: 'People' },
        { plugin: 'notifications', path: '/messages', label: 'Messages' },
      ],
    },
  ],
};

function studio(load = () => Promise.resolve([{ label: 'Diya Patel', detail: 'diya', to: '/admin/users?person=1' }])) {
  const people = fixturePlugin('people', '/admin/users', 'People page').plugin;
  return renderStudio({
    plugins: [
      homePlugin,
      fixturePlugin('admin', '/admin/settings/sign-in', 'Sign-in page').plugin,
      { ...people, find: [{ path: '/admin/users', title: 'People', one: 'a person', key: ['people', 'users'], load }] },
      fixturePlugin('notifications', '/messages', 'Messages page').plugin,
    ],
    nav,
  });
}

const key = onMac ? '{Meta>}k{/Meta}' : '{Control>}k{/Control}';

describe('search across the studio', () => {
  beforeAll(() => {
    Element.prototype.scrollIntoView = () => undefined;
  });

  it('opens_from_the_keyboard_and_finds_a_page_by_what_it_is_for', async () => {
    const { user, router } = studio();
    await screen.findByRole('button', { name: 'Search' });
    await user.keyboard(key);
    await user.type(screen.getByRole('combobox'), 'password');
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual(['Sign-inSettings']);
    await user.keyboard('{Enter}');
    expect(router.state.location.pathname).toBe('/admin/settings/sign-in');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('finds_things_a_plugin_offers_and_walks_them_with_the_arrows', async () => {
    const { user, router } = studio();
    await user.click(await screen.findByRole('button', { name: 'Search' }));
    await user.type(screen.getByRole('combobox'), 'p');
    const person = await screen.findByRole('option', { name: /Diya Patel/ });
    expect(person).toHaveAttribute('aria-selected', 'false');
    await user.keyboard('{ArrowUp}');
    expect(screen.getAllByRole('option').at(-1)).toHaveAttribute('aria-selected', 'true');
    await user.click(person);
    expect(router.state.location.search).toBe('?person=1');
  });

  it('says_when_nothing_matches_and_when_part_of_the_search_failed', async () => {
    const { user } = studio(() => Promise.reject(new Error('down')));
    await user.click(await screen.findByRole('button', { name: 'Search' }));
    await user.type(screen.getByRole('combobox'), 'zzz');
    expect(await screen.findByText('Some results could not be loaded.')).toBeInTheDocument();
  });

  it('puts_names_that_match_before_pages_that_only_mention_the_word', () => {
    const items = [
      { label: 'Limits', words: 'notebook', to: '/a' },
      { label: 'My notebooks', to: '/b' },
    ];
    expect(matching(items, 'notebook').map((item) => item.to)).toEqual(['/b', '/a']);
    expect(matching(items, 'notebook limits').map((item) => item.to)).toEqual(['/a']);
  });
});

describe('the top bar', () => {
  it('shows_how_many_messages_are_unread', async () => {
    server.use(serveApi('/api/notifications/inbox', { messages: [], unread: 12, email_ready: true }));
    studio();
    const bell = await screen.findByRole('link', { name: 'My messages, 12 unread' });
    expect(bell).toHaveTextContent('9+');
    expect(bell).toHaveAttribute('href', '/messages');
  });
});

describe('when the studio cannot be reached', () => {
  it('keeps_the_open_page_when_the_session_ends_and_recovers', async () => {
    const { user } = studio(() => Promise.reject(new StudioApiError(401, 'no session')));
    await screen.findByRole('heading', { level: 1, name: 'Welcome, Lakshmi' });
    server.use(failShellNav(401, 'no session'));
    await user.click(within(screen.getByRole('navigation', { name: 'Studio' })).getByRole('link', { name: 'My messages' }));
    await screen.findByRole('heading', { name: 'Messages page' });
    await user.click(screen.getByRole('button', { name: 'Search' }));
    await user.type(screen.getByRole('combobox'), 'diya');
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('form', { name: 'Sign in' })).not.toBeInTheDocument();
    const notice = await screen.findByRole('alert');
    expect(notice).toHaveTextContent('You have been signed out. This page is still open');
    expect(screen.getByRole('heading', { name: 'Messages page' })).toBeInTheDocument();
    server.use(serveShellNav(nav));
    await user.click(within(notice).getByRole('button', { name: 'I have signed in' }));
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    });
  });
});

describe('help', () => {
  it('answers_only_what_this_person_can_open', async () => {
    renderStudio({ plugins: [homePlugin, fixturePlugin('people', '/admin/users', 'People page').plugin], nav, path: '/help' });
    expect(await screen.findByRole('link', { name: 'Open people' })).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Open the audit log' })).not.toBeInTheDocument();
  });
});
