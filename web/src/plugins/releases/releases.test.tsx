import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { r0AdminNav, r0StudentNav } from '../../mocks/navigation';
import { releasePlan } from '../../mocks/r0';
import { plugins as livePlugins } from '..';
import { releasesPlugin } from '.';

const plugins = [...livePlugins, releasesPlugin];

const path = '/releases';

describe("what's built", () => {
  it('lists_each_release_with_its_state', async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const plan = await screen.findByRole('list', { name: 'Release plan' });
    expect(within(plan).getByRole('listitem', { name: 'R0' })).toHaveTextContent('Released');
    expect(within(plan).getByRole('listitem', { name: 'R1' })).toHaveTextContent('Planned');
  });

  it('lists_the_features_of_a_release_in_plain_words', async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const list = await screen.findByRole('list', { name: 'Features in R0' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(2);
    expect(list).toHaveTextContent('Students and teachers chat with the class model.');
    expect(screen.queryByRole('list', { name: 'Features in R1' })).not.toBeInTheDocument();
  });

  it('shows_loading_while_the_plan_is_fetched', async () => {
    server.use(holdApi('/api/releases/status'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByText('Loading the release plan')).toBeInTheDocument();
  });

  it('says_when_no_release_is_planned', async () => {
    server.use(serveApi('/api/releases/status', { releases: [] }));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'No releases are planned' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_plan_cannot_be_loaded', async () => {
    server.use(failApi('/api/releases/status', 500, 'Something broke.'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('Something broke.');
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi('/api/releases/status', 403, 'releases.view is required'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe("what's new", () => {
  const released = (id: string, theme: string, feature: string) => ({
    id,
    tag: 'v0.0.0',
    theme,
    work_packages: 'WP-99',
    demo: 'A demo',
    state: 'released' as const,
    features: [feature],
  });

  it('shows_people_who_are_not_admins_the_latest_two_releases_without_work_packages', async () => {
    server.use(
      serveApi('/api/releases/status', {
        releases: [
          released('R0', 'Sign in and chat', 'Everyone signs in.'),
          released('R1', 'Labs for students', 'Students open labs.'),
          released('R2', 'Bookings', 'Researchers book GPUs.'),
          ...releasePlan.releases.slice(1),
        ],
      }),
    );
    renderStudio({ plugins, nav: r0StudentNav, path });

    expect(await screen.findByRole('heading', { name: "What's new" })).toBeInTheDocument();
    const headings = (await screen.findAllByRole('heading', { level: 2 })).map((heading) => heading.textContent);
    expect(headings).toEqual(['Bookings', 'Labs for students']);
    expect(screen.getByRole('list', { name: 'New in Bookings' })).toHaveTextContent('Researchers book GPUs.');
    expect(screen.queryByText(/WP-/)).not.toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Release plan' })).not.toBeInTheDocument();
  });

  it('says_when_nothing_has_been_released', async () => {
    server.use(serveApi('/api/releases/status', { releases: releasePlan.releases.slice(1) }));
    renderStudio({ plugins, nav: r0StudentNav, path });

    expect(await screen.findByRole('heading', { name: 'Nothing new yet' })).toBeInTheDocument();
  });
});
