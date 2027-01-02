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
    server.use(
      serveApi('/api/labs/assigned', { labs: [tinyCnn, kannadaNews] }),
      serveApi(`/api/labs/assigned/${kannadaNews.assignment_id}`, {
        lab: kannadaNews,
        summary: 'Sort headlines by topic.',
        manifest: { rung: 'class_model', runtime: 'browser', memory_mb: null, input_tokens: 512, output_tokens: 128 },
        files: [],
        experiments: [],
        changes: null,
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    const next = await screen.findByRole('region', { name: 'Up next' });
    expect(next).toHaveTextContent('Kannada news classification');
    expect(await within(next).findByText('Sort headlines by topic.')).toBeInTheDocument();
    const handedIn = screen.getByRole('list', { name: 'Handed in' });
    expect(handedIn).toHaveTextContent('Mon, 18 Jan');
    expect(handedIn).toHaveTextContent('Submitted');
    expect(within(handedIn).getByRole('link', { name: /^Tiny CNN/ })).toHaveAttribute(
      'href',
      `/labs/${tinyCnn.assignment_id}`,
    );
    expect(within(handedIn).getByRole('link', { name: 'Open notebook for Tiny CNN' })).toHaveAttribute(
      'href',
      `/notebooks/${tinyCnn.lab_id}`,
    );
    expect(within(next).getByRole('link', { name: 'Open notebook for Kannada news classification' })).toBeInTheDocument();
  });

  it('puts_the_lab_due_next_first_when_an_older_one_was_missed', async () => {
    const missed = { ...kannadaNews, assignment_id: '00000000-0000-7000-8000-000000000301', title: 'Missed lab', due_at: '2020-01-01T04:00:00Z' };
    const coming = { ...kannadaNews, assignment_id: '00000000-0000-7000-8000-000000000302', title: 'Coming lab', due_at: '2099-01-01T04:00:00Z' };
    server.use(serveApi('/api/labs/assigned', { labs: [missed, coming] }));
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    expect(await screen.findByRole('region', { name: 'Up next' })).toHaveTextContent('Coming lab');
    expect(screen.getByText('Past due')).toBeInTheDocument();
  });

  it('finds_a_lab_by_a_word_in_its_title', async () => {
    const many = Array.from({ length: 7 }, (_, place) => ({
      ...tinyCnn,
      assignment_id: `00000000-0000-7000-8000-00000000010${String(place)}`,
      title: `Lab ${String(place)}`,
    }));
    server.use(serveApi('/api/labs/assigned', { labs: [...many, { ...kannadaNews, status: 'submitted' }] }));
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/labs' });

    await user.type(await screen.findByRole('searchbox', { name: 'Search your labs' }), 'kannada');

    const found = within(screen.getByRole('list', { name: '1 lab' }));
    expect(found.getByRole('link', { name: 'Kannada news classification' })).toBeInTheDocument();
    expect(found.queryByRole('link', { name: 'Lab 1' })).not.toBeInTheDocument();
  });

  it('puts_the_core_course_in_order_and_groups_the_rest_by_subject', async () => {
    const slugs = ['C03', 'G25', 'C01', 'G18', 'C05', 'C02'];
    server.use(
      serveApi('/api/labs/assigned', {
        labs: slugs.map((slug, place) => ({
          ...kannadaNews,
          slug,
          title: `Story ${slug}`,
          assignment_id: `00000000-0000-7000-8000-00000000020${String(place)}`,
          status: slug === 'C05' ? ('submitted' as const) : ('not_started' as const),
        })),
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/labs' });

    expect(await screen.findByRole('region', { name: 'Up next' })).toHaveTextContent('Story C01');
    const course = screen.getByRole('region', { name: 'Core course' });
    expect(within(course).getAllByRole('link', { name: /^Story/ }).map((link) => link.textContent)).toEqual([
      'Story C05',
      'Story C01',
      'Story C02',
      'Story G25',
    ]);
    expect(course).toHaveTextContent('1 of 4 handed in');
    expect(course).toHaveTextContent('Predict industrial equipment failures');
    expect(screen.getByRole('list', { name: 'Machine learning' })).toHaveTextContent('Story C03');
    expect(screen.getByRole('list', { name: 'Generative AI' })).toHaveTextContent('Story G18');
  });

  it('narrows_a_long_list_to_one_subject', async () => {
    const slugs = ['C03', 'C04', 'C06', 'C07', 'C08', 'G21', 'G24'];
    server.use(
      serveApi('/api/labs/assigned', {
        labs: slugs.map((slug, place) => ({
          ...kannadaNews,
          slug,
          title: `Story ${slug}`,
          assignment_id: `00000000-0000-7000-8000-00000000030${String(place)}`,
        })),
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/labs' });

    await user.click(await screen.findByRole('radio', { name: 'AI agents' }));

    const found = screen.getByRole('list', { name: '2 labs' });
    expect(found).toHaveTextContent('Story G21');
    expect(found).not.toHaveTextContent('Story C03');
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

    expect(await screen.findByRole('heading', { name: 'Tiny CNN' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open notebook' })).toHaveAttribute('href', `/notebooks/${tinyCnn.lab_id}`);
    expect(screen.getByRole('link', { name: 'See my submission' })).toHaveAttribute(
      'href',
      `/grading/assignments/${tinyCnn.assignment_id}`,
    );
    expect(screen.getByText('Customer feedback transformer sentiment')).toBeInTheDocument();
    expect(screen.getByText('CPU')).toBeInTheDocument();
    expect(screen.queryByText('1024 MB')).not.toBeInTheDocument();
    expect(screen.queryByText(/tokens in/)).not.toBeInTheDocument();
    expect(screen.getByText(/^Y3 Batch 1/)).toBeInTheDocument();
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
