import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { AssignedLab } from './api';

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Learn', entries: [{ plugin: 'labs', path: '/labs', label: 'My labs' }] },
  ],
};

const tinyCnn: AssignedLab = {
  assignment_id: '00000000-0000-7000-8000-000000000021',
  lab_id: '00000000-0000-7000-8000-000000000051',
  slug: 'G09',
  title: 'Tiny CNN',
  version: 1,
  rung: 'training_slice',
  runtime: 'server',
  opens_at: '2027-01-11T03:30:00Z',
  due_at: '2027-01-18T12:30:00Z',
  class_slot: {
    id: '00000000-0000-7000-8000-000000000031',
    cohort_id: '00000000-0000-7000-8000-000000000041',
    name: 'Y3 Batch 1',
    starts_at: '2027-01-14T04:30:00Z',
    ends_at: '2027-01-14T05:30:00Z',
  },
  cohort_id: '00000000-0000-7000-8000-000000000041',
  batch_name: 'Year 3 Batch 1',
  status: 'submitted',
};

const kannadaNews: AssignedLab = {
  ...tinyCnn,
  assignment_id: '00000000-0000-7000-8000-000000000022',
  slug: 'G21',
  title: 'Kannada news classification',
  rung: 'class_model',
  runtime: 'browser',
  class_slot: null,
  status: 'not_started',
};

describe('lab list', () => {
  it('lists_each_open_lab_with_its_due_date_and_a_way_to_open_the_notebook', async () => {
    server.use(serveApi('/api/labs/assigned', { labs: [tinyCnn, kannadaNews] }));
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    const table = await screen.findByRole('table', { name: 'Open labs' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows[0]).toHaveTextContent('Tiny CNN');
    expect(rows[0]).toHaveTextContent('G09');
    expect(rows[0]).toHaveTextContent('Mon, 18 Jan');
    expect(rows[0]).toHaveTextContent('Year 3 Batch 1');
    expect(rows[0]).toHaveTextContent('Submitted');
    expect(rows[1]).toHaveTextContent('Not started');
    expect(within(rows[0] ?? table).getByRole('link', { name: /^Tiny CNN/ })).toHaveAttribute(
      'href',
      `/labs/${tinyCnn.assignment_id}`,
    );
    expect(within(rows[0] ?? table).getByRole('link', { name: 'Open notebook for Tiny CNN' })).toHaveAttribute(
      'href',
      `/notebooks/${tinyCnn.lab_id}`,
    );
    expect(within(rows[1] ?? table).getByRole('link', { name: 'Open notebook for Kannada news classification' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_labs_are_fetched', async () => {
    server.use(holdApi('/api/labs/assigned'));
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    expect(await screen.findByText('Loading your labs')).toBeInTheDocument();
  });

  it('says_when_no_lab_is_open', async () => {
    server.use(serveApi('/api/labs/assigned', { labs: [] }));
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    expect(await screen.findByRole('heading', { name: 'No labs are open yet' })).toBeInTheDocument();
    expect(screen.getByText(/check that you are signed in with your REVA account/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Back to home' })).toHaveAttribute('href', '/');
  });

  it('offers_retry_when_the_labs_cannot_be_loaded', async () => {
    server.use(failApi('/api/labs/assigned', 503, 'Labs could not be read from the database.'));
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    expect(await screen.findByRole('alert')).toHaveTextContent('Labs could not be read from the database.');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('denies_a_person_whose_account_has_no_labs', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/labs' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe('lab page', () => {
  const path = `/labs/${tinyCnn.assignment_id}`;

  it('shows_the_next_step_the_class_and_the_files_to_download', async () => {
    server.use(
      serveApi(`/api/labs/assigned/${tinyCnn.assignment_id}`, {
        lab: tinyCnn,
        summary: 'Fit a small network and read its confusion matrix.',
        manifest: { rung: 'training_slice', runtime: 'server', memory_mb: 1024, input_tokens: 512, output_tokens: 128 },
        files: ['checks.py', 'notebook.ipynb'],
        experiments: [],
        changes: null,
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByRole('heading', { name: 'G09 · Tiny CNN' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open notebook' })).toHaveAttribute('href', `/notebooks/${tinyCnn.lab_id}`);
    expect(screen.getByRole('link', { name: 'Submit my work' })).toHaveAttribute(
      'href',
      `/grading/assignments/${tinyCnn.assignment_id}`,
    );
    expect(screen.getByText(/1 Open the notebook. 2 Work through it. 3 Submit it for grading./)).toBeInTheDocument();
    expect(screen.getByText(/You do not need a key/)).toBeInTheDocument();
    expect(screen.queryByText('1024 MB')).not.toBeInTheDocument();
    expect(screen.queryByText(/tokens in/)).not.toBeInTheDocument();
    expect(screen.getByText(/Run this lab in class: Y3 Batch 1/)).toBeInTheDocument();
    const files = screen.getByRole('list', { name: 'Lab files' });
    expect(within(files).getByRole('link', { name: 'Download notebook.ipynb' })).toHaveAttribute(
      'href',
      `/api/labs/assigned/${tinyCnn.assignment_id}/files/notebook.ipynb`,
    );
  });

  it('explains_a_lab_that_is_not_open', async () => {
    server.use(
      failApi(
        `/api/labs/assigned/${tinyCnn.assignment_id}`,
        404,
        'This lab is not open to you, or it does not exist. Open it from your lab list.',
      ),
    );
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('This lab is not open to you');
  });
});
