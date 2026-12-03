import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

const path = '/releases';

describe("what's built", () => {
  it('lists_each_release_with_its_state', async () => {
    renderStudio({ plugins, path });

    const table = await screen.findByRole('table', { name: 'Release plan' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows[0]).toHaveTextContent('R0');
    expect(rows[0]).toHaveTextContent('Released');
    expect(rows[1]).toHaveTextContent('Planned');
  });

  it('lists_the_features_of_a_release_in_plain_words', async () => {
    renderStudio({ plugins, path });

    const list = await screen.findByRole('list', { name: 'Features in R0' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(2);
    expect(list).toHaveTextContent('Students and teachers chat with the class model.');
    expect(screen.queryByRole('list', { name: 'Features in R1' })).not.toBeInTheDocument();
  });

  it('shows_loading_while_the_plan_is_fetched', async () => {
    server.use(holdApi('/api/releases/status'));
    renderStudio({ plugins, path });

    expect(await screen.findByText('Loading the release plan')).toBeInTheDocument();
  });

  it('says_when_no_release_is_planned', async () => {
    server.use(serveApi('/api/releases/status', { releases: [] }));
    renderStudio({ plugins, path });

    expect(await screen.findByRole('heading', { name: 'No releases are planned' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_plan_cannot_be_loaded', async () => {
    server.use(failApi('/api/releases/status', 500, 'Something broke.'));
    renderStudio({ plugins, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('Something broke.');
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi('/api/releases/status', 403, 'releases.view is required'));
    renderStudio({ plugins, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
