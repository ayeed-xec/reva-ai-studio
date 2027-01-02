import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { LabDetail } from './api';
import type { LibraryLabHistory, LibraryLabSummary, LibraryLabVersion, LibraryList } from './libraryApi';

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    {
      title: 'Teaching',
      entries: [
        { plugin: 'labs', path: '/teaching/labs', label: 'Labs' },
        { plugin: 'labs', path: '/teaching/library', label: 'Lab library' },
      ],
    },
  ],
};

const adminNav: ShellNav = {
  person: { display_name: 'Asha Rao', roles: ['Admin'] },
  sections: [
    ...facultyNav.sections,
    { title: 'Administration', entries: [{ plugin: 'labs', path: '/admin/library', label: 'Lab library' }] },
  ],
};

function renderAs(nav: ShellNav, path: string, rights?: string[]) {
  const admin = nav.person.roles.includes('Admin');
  const everywhere =
    rights ??
    (admin
      ? ['labs.create', 'labs.browse_library', 'labs.edit_library', 'labs.manage_library', 'people.manage_cohorts']
      : ['labs.create', 'labs.browse_library', 'labs.edit_library']);
  server.use(
    serveApi('/api/labs/labs', { labs: [] }),
    serveApi('/api/auth/me', {
      id: '00000000-0000-7000-8000-0000000000aa',
      display_name: nav.person.display_name,
      roles: nav.person.roles,
      permissions: everywhere,
      everywhere,
      labs: [],
      batches: [],
    }),
  );
  return renderStudio({ plugins, nav, path });
}

const sentiment: LibraryLabSummary = {
  id: 'nlp-sentiment-01',
  version: 2,
  status: 'ready',
  hidden: false,
  title: 'Sentiment of Kannada reviews',
  track: 'cpu',
  domain: 'NLP',
  modality: 'Text',
  year: 2,
  level: 'Intro',
  time: '90 minutes',
  courses: ['CS301', 'AI210'],
  program: 'B.Tech CSE',
  objective: 'Train a sentiment classifier.',
  has_checks: true,
};

const segmentation: LibraryLabSummary = {
  ...sentiment,
  id: 'cv-segmentation-02',
  version: 1,
  status: 'planned',
  title: 'Segment satellite images',
  track: 'gpu',
  domain: 'Vision',
  year: 3,
  level: 'Advanced',
  time: '2 hours',
  courses: ['CS450'],
};

const facets: LibraryList['facets'] = {
  courses: ['AI210', 'CS301', 'CS450'],
  years: [2, 3],
  tracks: ['cpu', 'gpu'],
  domains: ['NLP', 'Vision'],
  levels: ['Advanced', 'Intro'],
};

const sentimentVersion: LibraryLabVersion = {
  id: sentiment.id,
  version: 2,
  versions: [1, 2],
  latest_version: 2,
  hidden: false,
  manifest: {
    id: sentiment.id,
    title: sentiment.title,
    version: 2,
    status: 'ready',
    track: 'cpu',
    domain: 'NLP',
    modality: 'Text',
    year: 2,
    level: 'Intro',
    time: '90 minutes',
    courses: ['CS301', 'AI210'],
    course_mapping: 'CS301 unit 4: text classification.',
    program: 'B.Tech CSE',
    dataset: {
      name: 'Kannada product reviews',
      source_url: 'https://example.org/kannada-reviews',
      licence: 'CC BY 4.0',
      library_slug: 'kannada-reviews',
    },
    objective: 'Train a sentiment classifier on Kannada reviews.',
    steps: ['Load the reviews', 'Train a logistic regression', 'Read the confusion matrix'],
    expected_output: 'A confusion matrix and an accuracy above 0.8.',
    assessment: [
      { criterion: 'Model trains', points: 4 },
      { criterion: 'Confusion matrix explained', points: 6 },
    ],
  },
  starter: {
    cells: [
      { kind: 'markdown', source: '# Kannada sentiment\n\nRead the **reviews** and use `pandas`.\n\n- Load data\n- Explore <img src=x onerror=alert(1)>\n\n> Just count them.\n\n| Column | Meaning |\n|---|---|\n| stars | The rating |' },
      { kind: 'code', source: 'import pandas as pd\nreviews = pd.read_csv("~/datasets/kannada-reviews/train.csv")' },
    ],
  },
  has_solution: true,
  has_checks: true,
  uploaded_at: '2026-11-20T05:30:00Z',
};

const plannedVersion: LibraryLabVersion = {
  ...sentimentVersion,
  id: segmentation.id,
  version: 1,
  versions: [1],
  latest_version: 1,
  manifest: { ...sentimentVersion.manifest, id: segmentation.id, title: segmentation.title, version: 1, status: 'planned' },
  starter: null,
  has_solution: false,
  has_checks: false,
};

function serveLibrary(labs: LibraryLabSummary[], answerFacets = facets) {
  return serveApi('/api/labs/library/labs', { labs, facets: answerFacets });
}

const newLabId = '00000000-0000-7000-8000-000000000077';

function copiedLab(library: LabDetail['library']): LabDetail {
  return {
    id: newLabId,
    slug: 'NLP-SENTIMENT-01',
    title: 'Sentiment of Kannada reviews',
    summary: '',
    versions: [
      {
        number: 1,
        manifest: { rung: 'cpu_only', runtime: 'browser', memory_mb: null, input_tokens: 512, output_tokens: 128 },
        published_at: null,
        files: ['notebook.ipynb', 'solution.ipynb', 'checks.py'],
      },
    ],
    assignments: [],
    team: [],
    library,
    trials: [],
  };
}

function serveEditor(lab: LabDetail) {
  return [
    serveApi(`/api/labs/labs/${lab.id}`, lab),
    serveApi('/api/labs/class-slots', { class_slots: [] }),
    http.get(/\/api\/people\/(teaching\/)?cohorts$/, () => HttpResponse.json({ cohorts: [] })),
  ];
}

describe('lab library', () => {
  it('lists_the_labs_and_explains_that_planned_labs_cannot_be_used_yet', async () => {
    server.use(serveLibrary([sentiment, segmentation]));
    renderAs(facultyNav, '/teaching/library');

    const table = await screen.findByRole('list', { name: 'Labs in the library' });
    const rows = within(table).getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('Sentiment of Kannada reviews');
    expect(rows[0]).toHaveTextContent('nlp-sentiment-01');
    expect(rows[0]).toHaveTextContent('CS301, AI210');
    expect(rows[0]).toHaveTextContent('Year 2');
    expect(rows[0]).toHaveTextContent('CPU');
    expect(rows[0]).toHaveTextContent('90 minutes');
    expect(rows[0]).not.toHaveTextContent('Planned');
    expect(rows[1]).toHaveTextContent('GPU');
    expect(within(rows[1] ?? table).getByText('Planned')).toBeInTheDocument();
    expect(within(table).getByRole('link', { name: 'Sentiment of Kannada reviews' })).toHaveAttribute(
      'href',
      '/teaching/library/nlp-sentiment-01',
    );
    expect(screen.getByText(/you cannot use them until an administrator uploads the finished lab/)).toBeInTheDocument();
    expect(screen.queryByText('Hidden from faculty')).not.toBeInTheDocument();
  });

  it('sends_a_chosen_filter_to_the_server_and_keeps_it_in_the_address', async () => {
    const asked: URLSearchParams[] = [];
    server.use(
      http.get('*/api/labs/library/labs', ({ request }) => {
        const search = new URL(request.url).searchParams;
        asked.push(search);
        const labs = search.get('course') === 'CS450' ? [segmentation] : [sentiment, segmentation];
        return HttpResponse.json({ labs, facets });
      }),
    );
    const { user, router } = renderAs(facultyNav, '/teaching/library');

    await screen.findByRole('list', { name: 'Labs in the library' });
    const course = screen.getByRole('combobox', { name: 'Course' });
    expect(within(course).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Any course',
      'AI210',
      'CS301',
      'CS450',
    ]);
    expect(within(screen.getByRole('combobox', { name: 'Year' })).getByRole('option', { name: 'Year 3' })).toBeInTheDocument();
    await user.selectOptions(course, 'CS450');

    await waitFor(() => {
      expect(screen.queryByText('Sentiment of Kannada reviews')).not.toBeInTheDocument();
    });
    expect(asked.at(-1)?.get('course')).toBe('CS450');
    expect(router.state.location.search).toBe('?course=CS450');

    await user.type(screen.getByRole('searchbox', { name: 'Search' }), 'satellite');
    await user.click(within(screen.getByRole('main')).getByRole('button', { name: 'Search' }));
    await waitFor(() => {
      expect(asked.at(-1)?.get('q')).toBe('satellite');
    });
    expect(asked.at(-1)?.get('course')).toBe('CS450');
  });

  it('shows_the_lab_id_and_keeps_year_track_and_domain_under_more_filters', async () => {
    server.use(serveLibrary([sentiment]));
    const { user } = renderAs(facultyNav, '/teaching/library');

    const table = await screen.findByRole('list', { name: 'Labs in the library' });
    expect(within(table).queryByText('Planned')).not.toBeInTheDocument();
    expect(within(table).getByText('nlp-sentiment-01')).toBeInTheDocument();
    expect(within(table).getByRole('link', { name: 'Sentiment of Kannada reviews' })).toBeInTheDocument();
    const more = screen.getByText('More filters').closest('details');
    expect(more).not.toHaveAttribute('open');
    await user.click(screen.getByText('More filters'));
    expect(within(more ?? table).getByRole('combobox', { name: 'Track' })).toBeVisible();
  });

  it('filters_by_the_subject_and_the_device_each_lab_teaches_with', async () => {
    server.use(
      serveLibrary([
        { ...sentiment, id: 'C01', title: 'Machines' },
        { ...sentiment, id: 'G03', title: 'Leaves' },
      ]),
    );
    const { user, router } = renderAs(facultyNav, '/teaching/library?track=gpu');

    const list = await screen.findByRole('list', { name: 'Labs in the library' });
    expect(within(list).getAllByRole('link').map((link) => link.textContent)).toEqual(['Leaves']);
    expect(within(list).getByText('Crop leaf disease recognition')).toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: 'Machine learning' }));
    expect(await screen.findByRole('heading', { name: 'No lab matches these filters' })).toBeInTheDocument();
    expect(router.state.location.search).toBe('?track=gpu&subject=ml');
  });

  it('opens_more_filters_when_one_of_them_is_in_use', async () => {
    server.use(serveLibrary([sentiment]));
    renderAs(facultyNav, '/teaching/library?track=cpu');

    expect(await screen.findByText('More filters (1 in use)')).toBeInTheDocument();
    expect(screen.getByText('More filters (1 in use)').closest('details')).toHaveAttribute('open');
  });

  it('says_when_no_lab_matches_and_clears_the_filters', async () => {
    server.use(
      http.get('*/api/labs/library/labs', ({ request }) =>
        HttpResponse.json({ labs: new URL(request.url).search === '' ? [sentiment] : [], facets }),
      ),
    );
    const { user, router } = renderAs(facultyNav, '/teaching/library?track=gpu&level=Intro');

    expect(await screen.findByRole('heading', { name: 'No lab matches these filters' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Clear filters' }));

    expect(await screen.findByRole('list', { name: 'Labs in the library' })).toHaveTextContent('Sentiment of Kannada reviews');
    expect(router.state.location.search).toBe('');
  });

  it('explains_who_fills_an_empty_library', async () => {
    server.use(serveLibrary([], { courses: [], years: [], tracks: [], domains: [], levels: [] }));
    renderAs(facultyNav, '/teaching/library');

    expect(await screen.findByRole('heading', { name: 'The lab library is empty' })).toBeInTheDocument();
    expect(screen.getByText(/An administrator adds labs by uploading lab bundles under Administration, Lab library/)).toBeInTheDocument();
    expect(await screen.findByRole('link', { name: 'Create your own lab' })).toHaveAttribute('href', '/teaching/labs');
  });

  it('shows_an_admin_the_labs_hidden_from_faculty', async () => {
    server.use(serveLibrary([{ ...sentiment, hidden: true }]));
    renderAs(adminNav, '/teaching/library');

    const table = await screen.findByRole('list', { name: 'Labs in the library' });
    expect(within(table).getByText('Hidden from faculty')).toBeInTheDocument();
  });
});

describe('library lab preview', () => {
  it('shows_the_lab_details_and_the_starter_notebook_but_never_the_solution', async () => {
    server.use(serveLibrary([sentiment]), serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion));
    renderAs(facultyNav, `/teaching/library/${sentiment.id}`);

    expect(await screen.findByRole('heading', { level: 1, name: 'Sentiment of Kannada reviews' })).toBeInTheDocument();
    expect(screen.getByText('Train a sentiment classifier on Kannada reviews.')).toBeInTheDocument();
    const steps = within(screen.getByRole('region', { name: 'Steps' })).getAllByRole('listitem');
    expect(steps.map((step) => step.textContent)).toEqual([
      'Load the reviews',
      'Train a logistic regression',
      'Read the confusion matrix',
    ]);
    expect(screen.getByText('A confusion matrix and an accuracy above 0.8.')).toBeInTheDocument();
    const assessment = screen.getByRole('table', { name: 'Assessment' });
    expect(within(assessment).getAllByRole('row').at(-1)).toHaveTextContent('Total10');
    expect(screen.getByText('CS301 unit 4: text classification.')).toBeInTheDocument();
    expect(screen.getByText('B.Tech CSE')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'https://example.org/kannada-reviews' })).toHaveAttribute('rel', 'noreferrer');
    expect(screen.getByText('~/datasets/kannada-reviews/')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: "Add this lab's datasets" })).not.toBeInTheDocument();
    expect(screen.getByText('Includes a solution notebook')).toBeInTheDocument();
    expect(screen.getByText('Includes hidden grading checks')).toBeInTheDocument();

    const notebook = screen.getByRole('list', { name: 'Starter notebook' });
    expect(within(notebook).getByRole('heading', { name: 'Kannada sentiment' })).toBeInTheDocument();
    expect(within(notebook).getByText('reviews').tagName).toBe('STRONG');
    expect(within(notebook).getByText('pandas').tagName).toBe('CODE');
    expect(within(notebook).getByText('Explore <img src=x onerror=alert(1)>')).toBeInTheDocument();
    expect(notebook.querySelector('img')).toBeNull();
    expect(within(notebook).getByText('Just count them.').tagName).toBe('BLOCKQUOTE');
    expect(within(notebook).getByRole('cell', { name: 'The rating' })).toBeInTheDocument();
    expect(within(notebook).getByText('Code')).toBeInTheDocument();
    expect(within(notebook).getByText(/reviews = pd.read_csv/)).toBeInTheDocument();
    expect(screen.queryByText(/solution\.ipynb/)).not.toBeInTheDocument();
    expect(screen.queryByText(/checks\.py/)).not.toBeInTheDocument();

    expect(screen.getByRole('combobox', { name: 'Library version' })).toHaveValue('2');
    expect(screen.getByRole('link', { name: 'What changed since version 1' })).toHaveAttribute(
      'href',
      `/teaching/library/${sentiment.id}/compare?from=1&to=2`,
    );
  });

  it('lets_an_admin_add_the_labs_dataset_and_says_how_it_went', async () => {
    let asked = 0;
    server.use(
      serveLibrary([sentiment]),
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      http.post(`*/api/labs/library/labs/${sentiment.id}/versions/2/datasets`, () => {
        asked += 1;
        return HttpResponse.json({
          datasets: [
            {
              lab: sentiment.id,
              slug: 'kannada-reviews',
              name: 'Kannada product reviews',
              licence: 'CC BY 4.0',
              outcome: 'added',
              message: 'Added Kannada product reviews (1 file, 6.4 MB). Notebooks read it at ~/datasets/kannada-reviews/.',
            },
          ],
        });
      }),
    );
    const { user } = renderAs(adminNav, `/teaching/library/${sentiment.id}`);

    await user.click(await screen.findByRole('button', { name: "Add this lab's datasets" }));

    const results = await screen.findByRole('status', { name: 'Datasets' });
    expect(results).toHaveTextContent('Added Kannada product reviews (1 file, 6.4 MB).');
    expect(results).toHaveTextContent('Licence: CC BY 4.0');
    expect(asked).toBe(1);
  });

  it('makes_a_copy_with_the_chosen_code_and_title_and_opens_it_in_the_lab_editor', async () => {
    let posted: unknown;
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      http.post(`*/api/labs/library/labs/${sentiment.id}/versions/2/use`, async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json({ id: newLabId }, { status: 201 });
      }),
      ...serveEditor(copiedLab({ id: sentiment.id, version: 2, latest_version: 2, title: sentiment.title })),
    );
    const { user, router } = renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`);

    const form = await screen.findByRole('form', { name: 'Use this lab' });
    expect(within(form).getByText(/This makes your own copy as version 1\./)).toBeInTheDocument();
    const code = within(form).getByRole('textbox', { name: 'Lab code' });
    expect(code).toHaveValue('NLP-SENTIMENT-01');
    expect(within(form).getByRole('textbox', { name: 'Title' })).toHaveValue('Sentiment of Kannada reviews');
    await user.clear(code);
    await user.type(code, 'G30');
    await user.click(within(form).getByRole('button', { name: 'Use this lab' }));

    expect(await screen.findByRole('heading', { level: 1, name: /Sentiment of Kannada reviews/ })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(`/teaching/labs/${newLabId}`);
    expect(posted).toEqual({ slug: 'G30', title: 'Sentiment of Kannada reviews' });
  });

  it('shows_why_a_copy_could_not_be_made', async () => {
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      http.post(`*/api/labs/library/labs/${sentiment.id}/versions/2/use`, () =>
        HttpResponse.json(
          { code: 'slug_taken', message: 'Another lab already uses the code NLP-SENTIMENT-01. Choose a different code.' },
          { status: 409 },
        ),
      ),
    );
    const { user } = renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`);

    const form = await screen.findByRole('form', { name: 'Use this lab' });
    await user.click(within(form).getByRole('button', { name: 'Use this lab' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('Another lab already uses the code NLP-SENTIMENT-01.');
  });

  it('does_not_let_a_planned_lab_be_used_and_says_why', async () => {
    server.use(
      serveLibrary([sentiment, segmentation]),
      serveApi(`/api/labs/library/labs/${segmentation.id}/versions/1`, plannedVersion),
    );
    renderAs(facultyNav, `/teaching/library/${segmentation.id}`);

    const form = await screen.findByRole('form', { name: 'Use this lab' });
    expect(within(form).getByRole('button', { name: 'Use this lab' })).toBeDisabled();
    expect(within(form).getByText(/This lab is planned: its notebook and checks are not in the library yet/)).toBeInTheDocument();
    expect(screen.getByText(/its starter notebook is not in the library yet/)).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'Library version' })).not.toBeInTheDocument();
  });
});

describe('library version comparison', () => {
  it('lists_what_changed_and_says_the_faculty_lab_is_not_overwritten', async () => {
    server.use(
      http.get(`*/api/labs/library/labs/${sentiment.id}/compare`, ({ request }) => {
        const search = new URL(request.url).searchParams;
        return HttpResponse.json({
          id: sentiment.id,
          title: sentiment.title,
          from: Number(search.get('from')),
          to: Number(search.get('to')),
          changes: [{ field: 'Objective', before: 'Train a classifier.', after: 'Train a sentiment classifier.' }],
          starter_changed: true,
          solution_changed: false,
          checks_changed: true,
        });
      }),
    );
    renderAs(facultyNav, `/teaching/library/${sentiment.id}/compare?from=1&to=2`);

    const table = await screen.findByRole('table', { name: 'Changed lab details' });
    expect(within(table).getAllByRole('columnheader').map((header) => header.textContent)).toEqual([
      'Detail',
      'Version 1',
      'Version 2',
    ]);
    expect(within(table).getAllByRole('row')[1]).toHaveTextContent('ObjectiveTrain a classifier.Train a sentiment classifier.');
    const files = screen.getByRole('list', { name: 'Files' });
    expect(within(files).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'Starter notebookChanged',
      'Solution notebookUnchanged',
      'Hidden grading checksChanged',
    ]);
    expect(screen.getByText(/Nothing is overwritten/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Preview version 1' })).toHaveAttribute(
      'href',
      `/teaching/library/${sentiment.id}?version=1`,
    );
    expect(screen.getByRole('link', { name: 'Use version 2 as a new lab' })).toHaveAttribute(
      'href',
      `/teaching/library/${sentiment.id}?version=2`,
    );
  });
});

describe('lab library administration', () => {
  function serveAdminLists(labs: LibraryLabSummary[] = [sentiment]) {
    return [serveLibrary(labs), serveApi('/api/labs/library/bundles', { uploads: [] })];
  }

  it('uploads_a_bundle_and_lists_the_labs_it_added', async () => {
    let asked: URL | undefined;
    let type: string | null = null;
    server.use(
      ...serveAdminLists(),
      http.post('*/api/labs/library/bundles', ({ request }) => {
        asked = new URL(request.url);
        type = request.headers.get('content-type');
        return HttpResponse.json(
          {
            id: 'u1',
            file_name: 'term2.zip',
            added: [{ id: segmentation.id, version: 1, title: segmentation.title, status: 'planned' }],
            unchanged: [{ id: sentiment.id, version: 2, title: sentiment.title, status: 'ready' }],
          },
          { status: 201 },
        );
      }),
    );
    const { user } = renderAs(adminNav, '/admin/library');

    const form = await screen.findByRole('form', { name: 'Upload a bundle' });
    expect(within(form).getByText(/Every upload is recorded in the audit log/)).toBeInTheDocument();
    expect(within(form).getByRole('button', { name: 'Upload bundle' })).toBeDisabled();
    await user.upload(within(form).getByLabelText('Bundle file (.zip)'), new File(['PK'], 'term2.zip', { type: 'application/zip' }));
    await user.click(within(form).getByRole('button', { name: 'Upload bundle' }));

    const added = await within(form).findByRole('region', { name: 'Added' });
    expect(within(added).getByRole('link', { name: segmentation.title })).toHaveAttribute(
      'href',
      `/teaching/library/${segmentation.id}?version=1`,
    );
    expect(within(added).getByText('Planned')).toBeInTheDocument();
    expect(within(form).getByRole('region', { name: 'Already in the library' })).toHaveTextContent(sentiment.title);
    expect(asked?.searchParams.get('name')).toBe('term2.zip');
    expect(type).toBe('application/zip');
  });

  it('lists_each_problem_under_its_lab_when_a_bundle_is_refused', async () => {
    server.use(
      ...serveAdminLists(),
      http.post('*/api/labs/library/bundles', () =>
        HttpResponse.json(
          {
            code: 'bundle_invalid',
            message: 'The bundle has 3 problems.',
            problems: [
              { lab: 'nlp-sentiment-01', message: 'The assessment adds up to 9 marks, not 10.' },
              { lab: null, message: 'The bundle has no index.json.' },
              { lab: 'nlp-sentiment-01', message: 'starter.ipynb is missing.' },
            ],
          },
          { status: 422 },
        ),
      ),
    );
    const { user } = renderAs(adminNav, '/admin/library');

    const form = await screen.findByRole('form', { name: 'Upload a bundle' });
    await user.upload(within(form).getByLabelText('Bundle file (.zip)'), new File(['PK'], 'broken.zip', { type: 'application/zip' }));
    await user.click(within(form).getByRole('button', { name: 'Upload bundle' }));

    const alert = await within(form).findByRole('alert');
    expect(alert).toHaveTextContent('The bundle has 3 problems.');
    expect(alert).toHaveTextContent('Nothing was added.');
    expect(within(alert).getByRole('region', { name: 'Whole bundle' })).toHaveTextContent('The bundle has no index.json.');
    const lab = within(alert).getByRole('region', { name: 'Lab nlp-sentiment-01' });
    expect(within(lab).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'The assessment adds up to 9 marks, not 10.',
      'starter.ipynb is missing.',
    ]);
  });

  it('adds_every_labs_dataset_and_says_which_failed_and_why', async () => {
    server.use(
      ...serveAdminLists(),
      http.post('*/api/labs/library/datasets', () =>
        HttpResponse.json({
          datasets: [
            {
              lab: sentiment.id,
              slug: 'kannada-reviews',
              name: 'Kannada product reviews',
              licence: 'CC BY 4.0',
              outcome: 'present',
              message: 'Kannada product reviews is already in the dataset library, so it was left as it is.',
            },
            {
              lab: 'C01',
              slug: 'ai4i-2020-maintenance',
              name: 'AI4I 2020 maintenance',
              licence: 'CC BY 4.0',
              outcome: 'failed',
              message: 'AI4I 2020 maintenance was not added: https://example.org/601 answered 404 Not Found.',
            },
          ],
        }),
      ),
    );
    const { user } = renderAs(adminNav, '/admin/library');

    await user.click(await screen.findByRole('button', { name: "Add every lab's datasets" }));

    const results = await screen.findByRole('status', { name: 'Datasets' });
    const items = within(results).getAllByRole('listitem');
    expect(items[0]).toHaveTextContent('Already there');
    expect(items[1]).toHaveTextContent('Not added');
    expect(items[1]).toHaveTextContent('answered 404 Not Found');
  });

  it('hides_a_lab_from_faculty', async () => {
    let body: unknown;
    server.use(
      ...serveAdminLists(),
      http.put(`*/api/labs/library/labs/${sentiment.id}/hidden`, async ({ request }) => {
        body = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderAs(adminNav, '/admin/library');

    const table = await screen.findByRole('list', { name: 'Labs in the library' });
    await user.click(within(table).getByRole('button', { name: `Hide ${sentiment.title} from faculty` }));
    const dialog = await screen.findByRole('dialog', { name: `Hide ${sentiment.title} from faculty?` });
    expect(dialog).toHaveTextContent('Labs they already copied keep working');
    expect(body).toBeUndefined();
    await user.click(within(dialog).getByRole('button', { name: 'Hide' }));

    expect(await screen.findByText(/is hidden from faculty\. Labs they already copied keep working\./)).toBeInTheDocument();
    expect(body).toEqual({ hidden: true });
  });

  it('shows_the_upload_history', async () => {
    server.use(
      serveLibrary([sentiment]),
      serveApi('/api/labs/library/bundles', {
        uploads: [
          { id: 'u1', file_name: 'term2.zip', uploaded_by: 'Asha Rao', uploaded_at: '2026-11-20T05:30:00Z', added: 3, unchanged: 1 },
        ],
      }),
    );
    renderAs(adminNav, '/admin/library');

    const history = await screen.findByRole('table', { name: 'Upload history' });
    expect(within(history).getAllByRole('row')[1]).toHaveTextContent('term2.zip');
    expect(within(history).getAllByRole('row')[1]).toHaveTextContent('Asha Rao');
  });
});

describe('lab copied from the library', () => {
  it('says_a_newer_library_version_is_available_and_links_to_the_comparison', async () => {
    server.use(...serveEditor(copiedLab({ id: sentiment.id, version: 1, latest_version: 2, title: sentiment.title })));
    renderAs(facultyNav, `/teaching/labs/${newLabId}`);

    const source = await screen.findByRole('region', { name: 'From the lab library' });
    expect(source).toHaveTextContent('From the lab library: Sentiment of Kannada reviews (nlp-sentiment-01), library version 1.');
    expect(within(source).getByText('A newer library version is available')).toBeInTheDocument();
    expect(within(source).getByRole('link', { name: 'Compare' })).toHaveAttribute(
      'href',
      `/teaching/library/${sentiment.id}/compare?from=1&to=2`,
    );
  });

  it('says_nothing_about_a_newer_version_when_the_copy_is_current', async () => {
    server.use(...serveEditor(copiedLab({ id: sentiment.id, version: 2, latest_version: 2, title: sentiment.title })));
    renderAs(facultyNav, `/teaching/labs/${newLabId}`);

    const source = await screen.findByRole('region', { name: 'From the lab library' });
    expect(source).toHaveTextContent('library version 2');
    expect(screen.queryByText('A newer library version is available')).not.toBeInTheDocument();
    expect(within(source).queryByRole('link', { name: 'Compare' })).not.toBeInTheDocument();
  });

  it('shows_no_library_panel_for_a_lab_made_from_scratch', async () => {
    server.use(...serveEditor(copiedLab(null)));
    renderAs(facultyNav, `/teaching/labs/${newLabId}`);

    await screen.findByRole('heading', { level: 1, name: /Sentiment of Kannada reviews/ });
    expect(screen.queryByRole('region', { name: 'From the lab library' })).not.toBeInTheDocument();
  });
});

describe('editing a library lab', () => {
  it('saves_an_edit_as_a_new_library_version', async () => {
    let posted: unknown;
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/3`, {
        ...sentimentVersion,
        version: 3,
        versions: [1, 2, 3],
        latest_version: 3,
        manifest: { ...sentimentVersion.manifest, version: 3, title: 'Kannada review sentiment' },
      }),
      http.post(`*/api/labs/library/labs/${sentiment.id}/versions`, async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json({ id: sentiment.id, version: 3 }, { status: 201 });
      }),
    );
    const { user, router } = renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`);

    await user.click(await screen.findByRole('button', { name: 'Edit' }));
    const form = screen.getByRole('form', { name: `Edit ${sentiment.id}` });
    const title = within(form).getByRole('textbox', { name: 'Title' });
    await user.clear(title);
    await user.type(title, 'Kannada review sentiment');
    await user.upload(
      within(form).getByLabelText('Hidden grading checks (checks.py)'),
      new File(['def check_accuracy(points=10):\n    assert True\n'], 'checks.py', { type: 'text/x-python' }),
    );
    await user.click(within(form).getByRole('button', { name: 'Save as a new version' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Kannada review sentiment' })).toBeInTheDocument();
    expect(router.state.location.search).toBe('?version=3');
    expect(posted).toEqual({
      base_version: 2,
      manifest: { ...sentimentVersion.manifest, title: 'Kannada review sentiment' },
      checks: 'def check_accuracy(points=10):\n    assert True\n',
    });
  });

  it('lists_who_changed_what_and_restores_an_older_version', async () => {
    const history: LibraryLabHistory = {
      id: sentiment.id,
      can_edit: true,
      events: [
        {
          kind: 'edit',
          version: 2,
          restored_from: null,
          file_name: null,
          by: { name: 'Priya Nair', roles: ['Faculty'] },
          at: '2026-12-01T05:30:00Z',
          changes: [{ field: 'Title', before: 'Kannada sentiment', after: 'Sentiment of Kannada reviews' }],
          files: [
            {
              name: 'starter.ipynb',
              change: 'changed',
              diff: [
                { kind: 'skipped', text: '4' },
                { kind: 'removed', text: 'reviews = None' },
                { kind: 'added', text: 'reviews = pd.read_csv(path)' },
              ],
            },
            { name: 'checks.py', change: 'changed', diff: null },
          ],
        },
        {
          kind: 'upload',
          version: 1,
          restored_from: null,
          file_name: 'reva-labs.zip',
          by: { name: 'Asha Rao', roles: ['Admin'] },
          at: '2026-11-20T05:30:00Z',
          changes: [],
          files: [],
        },
      ],
    };
    let restored = false;
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/3`, { ...sentimentVersion, version: 3 }),
      serveApi(`/api/labs/library/labs/${sentiment.id}/history`, history),
      http.post(`*/api/labs/library/labs/${sentiment.id}/versions/1/restore`, () => {
        restored = true;
        return HttpResponse.json({ id: sentiment.id, version: 3 }, { status: 201 });
      }),
    );
    const { user, router } = renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`);

    await user.click(await screen.findByRole('tab', { name: 'History' }));
    const changes = await screen.findByRole('list', { name: 'Changes' });
    expect(within(changes).getByRole('heading', { name: 'Version 2 saved from an edit' })).toBeInTheDocument();
    expect(within(changes).getByText(/Priya Nair \(Faculty\)/)).toBeInTheDocument();
    expect(within(changes).getByRole('heading', { name: 'Version 1 uploaded in reva-labs.zip' })).toBeInTheDocument();
    expect(within(changes).getByRole('cell', { name: 'Sentiment of Kannada reviews' })).toBeInTheDocument();
    const diff = within(changes).getByLabelText('Starter notebook changes');
    expect(diff).toHaveTextContent('- reviews = None');
    expect(diff).toHaveTextContent('+ reviews = pd.read_csv(path)');
    expect(diff).toHaveTextContent('… 4 unchanged lines');
    expect(within(changes).getByText('Its contents are never shown here.')).toBeInTheDocument();
    expect(within(changes).queryByRole('button', { name: 'Restore version 2' })).not.toBeInTheDocument();

    await user.click(within(changes).getByRole('button', { name: 'Restore version 1' }));

    await waitFor(() => {
      expect(router.state.location.search).toBe('?version=3');
    });
    expect(restored).toBe(true);
  });

  it('shows_no_edit_button_or_history_to_people_without_the_rights', async () => {
    server.use(serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion));
    renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`, ['labs.open']);

    expect(await screen.findByRole('heading', { level: 1, name: 'Sentiment of Kannada reviews' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
    expect(screen.queryByRole('tab', { name: 'History' })).not.toBeInTheDocument();
  });

  it('shows_the_history_but_no_edit_button_to_someone_who_may_only_browse', async () => {
    server.use(serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion));
    renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`, ['labs.browse_library']);

    expect(await screen.findByRole('tab', { name: 'History' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Edit' })).not.toBeInTheDocument();
  });
});

describe('trying a library lab', () => {
  const trialId = '00000000-0000-4000-8000-0000000000c1';
  const running = {
    id: trialId,
    version: 2,
    notebook_path: `/notebooks/${trialId}`,
    state: 'running' as const,
    checks: [],
    points_earned: 0,
    points_possible: 0,
    reason: null,
    output: [],
    experiments: [],
    started_at: '2026-12-05T05:30:00Z',
    finished_at: null,
  };
  const checked = {
    ...running,
    state: 'checked' as const,
    checks: [
      { name: 'loads_the_reviews', points: 4, passed: true, message: '' },
      { name: 'accuracy_above_baseline', points: 6, passed: false, message: 'accuracy was 0.61, below 0.8' },
    ],
    points_earned: 4,
    points_possible: 10,
    output: [{ source: 'model.fit(x)', text: '', error: 'ValueError: x is empty' }],
    finished_at: '2026-12-05T05:31:00Z',
  };

  it('opens_the_student_notebook_and_shows_each_hidden_check_once_the_grader_finishes', async () => {
    let started = false;
    let polls = 0;
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      http.post(`*/api/labs/library/labs/${sentiment.id}/versions/2/trials`, () => {
        started = true;
        return HttpResponse.json(running, { status: 201 });
      }),
      http.get(`*/api/labs/library/labs/${sentiment.id}/trials/${trialId}`, () => {
        polls += 1;
        return HttpResponse.json(checked);
      }),
    );
    const { user } = renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`);

    const panel = await screen.findByRole('region', { name: 'Try this lab' });
    expect(within(panel).getByText(/never counted as grades/)).toBeInTheDocument();
    await user.click(within(panel).getByRole('button', { name: 'Try this lab' }));

    expect(await within(panel).findByRole('link', { name: 'Open the student notebook' })).toHaveAttribute(
      'href',
      `/notebooks/${trialId}`,
    );
    const checks = await within(panel).findByRole('table', { name: 'Hidden checks' }, { timeout: 5000 });
    expect(within(checks).getByText('loads_the_reviews')).toBeInTheDocument();
    expect(within(checks).getByText('Passed')).toBeInTheDocument();
    expect(within(checks).getByText('Failed')).toBeInTheDocument();
    expect(within(checks).getByText('accuracy was 0.61, below 0.8')).toBeInTheDocument();
    expect(within(panel).getByText('The solution scored 4 of 10 marks.')).toBeInTheDocument();
    expect(within(panel).getByText('ValueError: x is empty')).toBeInTheDocument();
    expect(started).toBe(true);
    expect(polls).toBeGreaterThan(0);
  });

  it('offers_no_trial_to_someone_who_may_not_edit_library_labs_or_for_a_planned_lab', async () => {
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      serveLibrary([sentiment, segmentation]),
      serveApi(`/api/labs/library/labs/${segmentation.id}/versions/1`, plannedVersion),
    );
    renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`, ['labs.create', 'labs.browse_library']);

    expect(await screen.findByRole('heading', { level: 1, name: 'Sentiment of Kannada reviews' })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Try this lab' })).not.toBeInTheDocument();
  });

  it('offers_no_trial_for_a_planned_lab', async () => {
    server.use(
      serveLibrary([sentiment, segmentation]),
      serveApi(`/api/labs/library/labs/${segmentation.id}/versions/1`, plannedVersion),
    );
    renderAs(facultyNav, `/teaching/library/${segmentation.id}`);

    expect(await screen.findByRole('form', { name: 'Use this lab' })).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Try this lab' })).not.toBeInTheDocument();
  });

  it('lists_trial_runs_in_the_history', async () => {
    const history: LibraryLabHistory = {
      id: sentiment.id,
      can_edit: true,
      events: [
        {
          kind: 'trial',
          version: 2,
          restored_from: null,
          file_name: null,
          by: { name: 'Priya Nair', roles: ['Faculty'] },
          at: '2026-12-05T05:30:00Z',
          changes: [],
          files: [],
        },
      ],
    };
    server.use(
      serveApi(`/api/labs/library/labs/${sentiment.id}/versions/2`, sentimentVersion),
      serveApi(`/api/labs/library/labs/${sentiment.id}/history`, history),
    );
    const { user } = renderAs(facultyNav, `/teaching/library/${sentiment.id}?version=2`);

    await user.click(await screen.findByRole('tab', { name: 'History' }));

    expect(await screen.findByText('Version 2 tried, as a trial that never counts as a grade')).toBeInTheDocument();
    expect(screen.getByText(/Priya Nair \(Faculty\)/)).toBeInTheDocument();
  });
});
