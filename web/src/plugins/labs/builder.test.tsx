import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { ClassSlot, LabCapacity, LabDetail } from './api';

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Teaching', entries: [{ plugin: 'labs', path: '/teaching/labs', label: 'Labs' }] },
  ],
};

const adminNav: ShellNav = {
  person: { display_name: 'Asha Rao', roles: ['Admin'] },
  sections: facultyNav.sections,
};

const labId = '00000000-0000-7000-8000-000000000051';
const priya = { id: '00000000-0000-7000-8000-0000000000f1', display_name: 'Priya Nair', role: 'lead' as const, until: null };

const batchTwo: ClassSlot = {
  id: '00000000-0000-7000-8000-000000000031',
  cohort_id: '00000000-0000-7000-8000-000000000041',
  name: 'Y3 Batch 2',
  starts_at: '2027-01-14T04:30:00Z',
  ends_at: '2027-01-14T05:30:00Z',
};

const taught = {
  id: batchTwo.cohort_id,
  name: 'Year 3 Batch 2',
  programme: null,
  year_of_study: 3,
  enrolled: 40,
  faculty: [],
};

function serveBatches(...cohorts: (typeof taught)[]) {
  return http.get(/\/api\/people\/(teaching\/)?cohorts$/, () => HttpResponse.json({ cohorts }));
}

const leadRights = ['labs.author', 'labs.manage_team', 'labs.publish', 'people.list_faculty'];

function rightsOf(nav: ShellNav) {
  if (nav.person.roles.includes('Admin')) {
    return { everywhere: ['labs.create', 'people.manage_cohorts', ...leadRights], labs: [] };
  }
  const lead = nav.person.display_name === priya.display_name;
  return { everywhere: ['labs.create'], labs: [{ id: labId, permissions: lead ? leadRights : ['labs.publish'] }] };
}

function renderAs(nav: ShellNav, path: string) {
  const { everywhere, labs } = rightsOf(nav);
  server.use(
    serveApi('/api/auth/me', {
      id: '00000000-0000-7000-8000-0000000000aa',
      display_name: nav.person.display_name,
      roles: nav.person.roles,
      permissions: [...everywhere, ...labs.flatMap((lab) => lab.permissions)],
      everywhere,
      labs,
      batches: [],
    }),
  );
  return renderStudio({ plugins, nav, path });
}

async function openDialog(user: ReturnType<typeof renderAs>['user'], button: string, form: string) {
  await user.click(await screen.findByRole('button', { name: button }));
  return screen.findByRole('form', { name: form });
}

function trainingLab(publishedAt: string | null, team: LabDetail['team'] = [priya]): LabDetail {
  return {
    id: labId,
    slug: 'G21',
    title: 'LoRA on regional text',
    summary: '',
    versions: [
      {
        number: 1,
        manifest: { rung: 'training_slice', runtime: 'server', memory_mb: 1024, input_tokens: 512, output_tokens: 128 },
        published_at: publishedAt,
        files: ['checks.py', 'notebook.ipynb'],
      },
    ],
    assignments: [],
    team,
    library: null,
    trials: [],
  };
}

function modelLab(publishedAt: string | null, team: LabDetail['team'] = [priya]): LabDetail {
  const lab = trainingLab(publishedAt, team);
  return {
    ...lab,
    versions: lab.versions.map((version) => ({
      ...version,
      manifest: { rung: 'class_model', runtime: 'browser', memory_mb: null, input_tokens: 512, output_tokens: 128 },
    })),
  };
}

function serveCapacity(answer: LabCapacity) {
  return http.get(`*/api/labs/labs/${labId}/versions/1/capacity`, () => HttpResponse.json(answer));
}

const editorPath = `/teaching/labs/${labId}`;
const stepPath = (step: string) => `${editorPath}?step=${step}`;

describe('labs list', () => {
  it('lists_my_labs_with_their_lead_and_the_upcoming_class_sessions', async () => {
    server.use(
      serveApi('/api/labs/labs', {
        labs: [
          { id: labId, slug: 'G21', title: 'LoRA on regional text', latest_version: 2, latest_published: false, assignments: 1, batches: [{ id: taught.id, name: 'Year 3 Batch 2', submitted: 12, enrolled: 40 }], team: [priya] },
        ],
      }),
      serveApi('/api/labs/class-slots', { class_slots: [batchTwo] }),
      serveBatches(taught),
    );
    renderAs(facultyNav, '/teaching/labs');

    const labs = await screen.findByRole('list', { name: 'Your labs' });
    expect(within(labs).getByRole('link', { name: /LoRA on regional text/ })).toHaveAttribute('href', editorPath);
    expect(within(labs).getByText('Priya Nair')).toBeInTheDocument();
    expect(within(labs).getByText('Version 2 draft')).toBeInTheDocument();
    expect(within(labs).getByText('Year 3 Batch 2: 12 of 40 submitted')).toBeInTheDocument();
    const sessions = await screen.findByRole('list', { name: 'Upcoming class sessions' });
    expect(within(sessions).getByText('Y3 Batch 2')).toBeInTheDocument();
    expect(within(sessions).getByText('Year 3 Batch 2')).toBeInTheDocument();
  });

  it('offers_to_create_the_first_lab_when_there_are_none', async () => {
    server.use(serveApi('/api/labs/labs', { labs: [] }), serveApi('/api/labs/class-slots', { class_slots: [] }), serveBatches(taught));
    const { user } = renderAs(facultyNav, '/teaching/labs');

    expect(await screen.findByRole('heading', { name: 'No labs yet' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Create a lab' }));
    expect(screen.getByRole('textbox', { name: 'Lab code' })).toHaveFocus();
  });

  it('does_not_ask_for_class_sessions_when_the_faculty_teaches_no_batch', async () => {
    let askedForSessions = false;
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      http.get('*/api/labs/class-slots', () => {
        askedForSessions = true;
        return HttpResponse.json({ title: 'Forbidden' }, { status: 403 });
      }),
      serveBatches(),
    );
    renderAs(facultyNav, '/teaching/labs');

    expect(await screen.findByText(/You do not teach any batch yet/)).toBeInTheDocument();
    expect(screen.queryByText('Class sessions could not be loaded')).not.toBeInTheDocument();
    expect(askedForSessions).toBe(false);
  });

  it('offers_an_admin_every_batch_to_schedule_a_class_session_for', async () => {
    const batchAdminNav: ShellNav = {
      person: adminNav.person,
      sections: [
        ...adminNav.sections,
        { title: 'Administration', entries: [{ plugin: 'people', path: '/admin/batches', label: 'Batches' }] },
      ],
    };
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      http.get('*/api/people/teaching/cohorts', () => HttpResponse.json({ title: 'Forbidden' }, { status: 403 })),
      serveApi('/api/people/cohorts', { cohorts: [taught] }),
    );
    const { user } = renderAs(batchAdminNav, '/teaching/labs');

    await openDialog(user, 'New class session', 'New class session');
    expect(await screen.findByRole('option', { name: 'Year 3 Batch 2' })).toBeInTheDocument();
    expect(screen.queryByText('Your batches could not be loaded')).not.toBeInTheDocument();
  });

  it('lets_an_admin_find_the_labs_that_have_no_lead', async () => {
    server.use(
      serveApi('/api/labs/labs', {
        labs: [
          { id: labId, slug: 'G21', title: 'LoRA on regional text', latest_version: 1, latest_published: true, assignments: 0, batches: [], team: [] },
          { id: 'other', slug: 'G09', title: 'Tiny CNN', latest_version: 1, latest_published: true, assignments: 0, batches: [], team: [priya] },
        ],
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    const { user } = renderAs(adminNav, '/teaching/labs');

    const labs = await screen.findByRole('list', { name: 'Your labs' });
    expect(within(labs).getByText('No lead')).toBeInTheDocument();
    await user.click(screen.getByRole('checkbox', { name: /Show only labs with no lead \(1\)/ }));
    expect(within(screen.getByRole('list', { name: 'Your labs' })).getAllByRole('link')).toHaveLength(1);
    expect(screen.queryByText('Tiny CNN')).not.toBeInTheDocument();
  });

  it('filters_the_labs_by_subject_and_by_what_they_teach', async () => {
    const labs = ['C01', 'C02', 'C03', 'G21', 'G22', 'G25', 'D01'].map((slug) => ({
      id: `lab-${slug}`,
      slug,
      title: `Story ${slug}`,
      latest_version: 1,
      latest_published: true,
      assignments: 0,
      batches: [],
      team: [priya],
    }));
    server.use(serveApi('/api/labs/labs', { labs }), serveApi('/api/labs/class-slots', { class_slots: [] }), serveBatches(taught));
    const { user } = renderAs(facultyNav, '/teaching/labs');

    const list = await screen.findByRole('list', { name: 'Your labs' });
    expect(within(list).getByText('Semantic search')).toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: 'AI agents' }));
    expect(within(screen.getByRole('list', { name: 'Your labs' })).getAllByRole('link')).toHaveLength(3);
    await user.type(screen.getByRole('searchbox', { name: 'Search your labs' }), 'semantic');
    expect(within(screen.getByRole('list', { name: 'Your labs' })).getAllByRole('link')).toHaveLength(1);
    await user.type(screen.getByRole('searchbox', { name: 'Search your labs' }), ' nothing');
    await user.click(screen.getByRole('button', { name: 'Show all labs' }));
    expect(within(screen.getByRole('list', { name: 'Your labs' })).getAllByRole('link')).toHaveLength(7);
  });

  it('creates_a_lab_and_continues_to_the_team_step', async () => {
    let created: unknown;
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.post('*/api/labs/labs', async ({ request }) => {
        created = await request.json();
        return HttpResponse.json({ id: labId }, { status: 201 });
      }),
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null, [])),
      serveApi('/api/people/faculty', { faculty: [{ id: priya.id, display_name: priya.display_name }] }),
    );
    const { user, router } = renderAs(adminNav, '/teaching/labs');

    const form = await openDialog(user, 'Create a lab', 'New lab');
    await user.type(within(form).getByRole('textbox', { name: 'Lab code' }), 'G21');
    await user.type(within(form).getByRole('textbox', { name: 'Title' }), 'LoRA on regional text');
    await user.selectOptions(
      within(form).getByRole('combobox', { name: 'What does this lab need?' }),
      'Train a small model together (needs the class GPU for the session)',
    );
    await user.click(within(form).getByRole('button', { name: 'Create lab and continue' }));

    expect(await screen.findByRole('heading', { name: 'LoRA on regional text' })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(editorPath);
    expect(created).toMatchObject({ slug: 'G21', manifest: { rung: 'training_slice', runtime: 'server', memory_mb: 1024 } });
    const steps = screen.getByRole('list', { name: 'Steps' });
    expect(within(steps).getByRole('button', { name: /Team/ })).toHaveAttribute('aria-current', 'step');
    expect(within(steps).getByText('Next: Add a lead')).toBeInTheDocument();
    expect(screen.getByText(/No one teaches this lab yet/)).toBeInTheDocument();
  });

  it('reads_the_rights_again_after_creating_a_lab_so_the_new_lead_can_edit_it', async () => {
    const { user } = renderAs(facultyNav, '/teaching/labs');
    let rightsRead = 0;
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.post('*/api/labs/labs', () => HttpResponse.json({ id: labId }, { status: 201 })),
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null)),
      http.get('*/api/auth/me', () => {
        rightsRead += 1;
        return HttpResponse.json({
          id: '00000000-0000-7000-8000-0000000000aa',
          display_name: priya.display_name,
          roles: ['Faculty'],
          permissions: ['labs.create', ...leadRights],
          everywhere: ['labs.create'],
          labs: [{ id: labId, permissions: leadRights }],
          batches: [],
        });
      }),
    );

    const form = await openDialog(user, 'Create a lab', 'New lab');
    const before = rightsRead;
    await user.type(within(form).getByRole('textbox', { name: 'Lab code' }), 'G21');
    await user.type(within(form).getByRole('textbox', { name: 'Title' }), 'LoRA on regional text');
    await user.click(within(form).getByRole('button', { name: 'Create lab and continue' }));

    expect(await screen.findByRole('heading', { name: 'LoRA on regional text' })).toBeInTheDocument();
    expect(rightsRead).toBeGreaterThan(before);
  });

  it('shows_why_a_lab_could_not_be_created_in_one_sentence', async () => {
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.post('*/api/labs/labs', () =>
        HttpResponse.json(
          { code: 'slug_taken', message: 'Another lab already uses the code G21. Choose a different code.' },
          { status: 409 },
        ),
      ),
    );
    const { user } = renderAs(facultyNav, '/teaching/labs');

    const form = await openDialog(user, 'Create a lab', 'New lab');
    await user.type(within(form).getByRole('textbox', { name: 'Lab code' }), 'G21');
    await user.type(within(form).getByRole('textbox', { name: 'Title' }), 'Again');
    await user.click(within(form).getByRole('button', { name: 'Create lab and continue' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('Another lab already uses the code G21.');
  });

  it('adds_a_class_session_for_a_batch_the_faculty_member_teaches', async () => {
    let posted: unknown;
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.post('*/api/labs/class-slots', async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json({ ...batchTwo, name: 'Thursday lab' }, { status: 201 });
      }),
    );
    const { user } = renderAs(facultyNav, '/teaching/labs');

    const form = await openDialog(user, 'New class session', 'New class session');
    const batch = await within(form).findByRole('combobox', { name: 'Batch' });
    expect(batch).toHaveValue(taught.id);
    await user.type(within(form).getByRole('textbox', { name: 'Session name' }), 'Thursday lab');
    await user.click(within(form).getByRole('button', { name: 'Add class session' }));

    expect(await screen.findByText(/Added class session/)).toBeInTheDocument();
    expect(posted).toMatchObject({ name: 'Thursday lab', cohort_id: taught.id });
  });
});

describe('publish to a batch', () => {
  it('offers_only_the_batches_the_person_teaches_and_publishes_to_the_one_chosen', async () => {
    let posted: unknown;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, modelLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught, { ...taught, id: 'second', name: 'Year 3 Batch 3' }),
      http.post(`*/api/labs/labs/${labId}/versions/1/assignments`, async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json({ id: 'a1', capacity: 'ready' }, { status: 201 });
      }),
    );
    const { user } = renderAs(facultyNav, editorPath);

    const form = await screen.findByRole('form', { name: 'Publish' });
    const picker = await within(form).findByRole('combobox', { name: 'Batch' });
    expect(within(picker).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Choose a batch',
      'Year 3 Batch 2',
      'Year 3 Batch 3',
    ]);
    expect(within(form).getByRole('button', { name: 'Publish to a batch' })).toBeDisabled();
    await user.selectOptions(picker, 'second');
    await user.click(within(form).getByRole('button', { name: 'Publish to Year 3 Batch 3' }));

    expect(await screen.findAllByText(/Published G21 to Year 3 Batch 3\. Students see it from/)).not.toHaveLength(0);
    expect(posted).toMatchObject({ cohort_id: 'second', class_slot_id: null });
    expect(within(form).getByRole('link', { name: 'See submissions' })).toHaveAttribute('href', '/grading/review');
  });

  it('offers_an_admin_every_batch_even_those_they_do_not_teach', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, modelLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveApi('/api/people/cohorts', { cohorts: [taught, { ...taught, id: 'second', name: 'Year 3 Batch 3' }] }),
      http.get('*/api/people/teaching/cohorts', () => HttpResponse.json({ code: 'forbidden', message: 'No.' }, { status: 403 })),
    );
    renderAs(adminNav, editorPath);

    const form = await screen.findByRole('form', { name: 'Publish' });
    expect(await within(form).findByRole('option', { name: 'Year 3 Batch 3' })).toBeInTheDocument();
  });

  it('picks_the_only_batch_for_a_person_who_teaches_one', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, modelLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(facultyNav, editorPath);

    const form = await screen.findByRole('form', { name: 'Publish' });
    expect(await within(form).findByRole('button', { name: 'Publish to Year 3 Batch 2' })).toBeEnabled();
  });

  it('says_what_to_do_when_the_person_teaches_no_batch', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(),
    );
    renderAs(facultyNav, editorPath);

    expect(await screen.findByRole('heading', { name: 'You do not teach any batch yet' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Go to My batches' })).toHaveAttribute('href', '/batches');
  });

  it('names_the_class_holding_the_gpu_and_blocks_publishing_into_it', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null)),
      serveApi('/api/labs/class-slots', { class_slots: [batchTwo] }),
      serveBatches(taught),
      serveCapacity({
        state: 'conflict',
        conflict: { class_name: 'Y3 Batch 1', lab_title: 'Tiny CNN', starts_at: batchTwo.starts_at, ends_at: batchTwo.ends_at },
      }),
    );
    const { user } = renderAs(facultyNav, stepPath('publish'));

    const form = await screen.findByRole('form', { name: 'Publish' });
    expect(within(form).getByText(/Pick a class session so the studio can reserve the training GPU/)).toBeInTheDocument();
    await within(form).findByRole('option', { name: /^Y3 Batch 2/ });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Class session' }), batchTwo.id);

    expect(await within(form).findByText(/reserved for Y3 Batch 1 \(Tiny CNN\)/)).toBeInTheDocument();
    expect(within(form).getByText('Conflict')).toBeInTheDocument();
    expect(within(form).getByRole('button', { name: 'Publish to Year 3 Batch 2' })).toBeDisabled();
  });

  it('shows_the_refusal_when_another_class_took_the_gpu_first', async () => {
    const message =
      'The shared training GPU is already reserved for Y3 Batch 1 (Tiny CNN) at that time. Pick another class session, or change this lab to use the class model.';
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null)),
      serveApi('/api/labs/class-slots', { class_slots: [batchTwo] }),
      serveBatches(taught),
      serveCapacity({ state: 'reserved', conflict: null }),
      http.post(`*/api/labs/labs/${labId}/versions/1/assignments`, () =>
        HttpResponse.json({ code: 'capacity_conflict', message }, { status: 409 }),
      ),
    );
    const { user } = renderAs(facultyNav, stepPath('publish'));

    const form = await screen.findByRole('form', { name: 'Publish' });
    await within(form).findByRole('option', { name: /^Y3 Batch 2/ });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Class session' }), batchTwo.id);
    expect(await within(form).findByText('Reserved')).toBeInTheDocument();
    await user.click(within(form).getByRole('button', { name: 'Publish to Year 3 Batch 2' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent(message);
  });

  it('asks_for_the_notebook_and_checks_before_publishing_and_offers_starter_files', async () => {
    const draft = trainingLab(null);
    server.use(
      serveApi(`/api/labs/labs/${labId}`, {
        ...draft,
        versions: draft.versions.map((version) => ({ ...version, files: ['notebook.ipynb'] })),
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    const { user } = renderAs(facultyNav, editorPath);

    expect(await screen.findByText('Add checks.py to the lab files before publishing.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Remove notebook.ipynb' })).toBeEnabled();
    await user.click(screen.getByRole('button', { name: /^\S*\s*Publish/ }));
    expect(await screen.findByRole('button', { name: 'Publish to Year 3 Batch 2' })).toBeDisabled();
  });

  it('removes_a_lab_file_and_puts_it_back_on_undo', async () => {
    const draft = trainingLab(null);
    let removed = false;
    let restored: string | null = null;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, {
        ...draft,
        versions: draft.versions.map((version) => ({ ...version, files: ['notebook.ipynb', 'checks.py'] })),
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.get(`*/api/labs/labs/${labId}/versions/:version/files/checks.py`, () =>
        HttpResponse.text('def check_one():\n    pass\n'),
      ),
      http.delete(`*/api/labs/labs/${labId}/versions/:version/files/checks.py`, () => {
        removed = true;
        return new HttpResponse(null, { status: 204 });
      }),
      http.put(`*/api/labs/labs/${labId}/versions/:version/files/:name`, ({ params }) => {
        restored = String(params.name);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderAs(facultyNav, stepPath('content'));

    await user.click(await screen.findByRole('button', { name: 'Remove checks.py' }));
    expect(await screen.findByText(/Removed checks\.py from version/)).toBeInTheDocument();
    expect(removed).toBe(true);
    await user.click(screen.getByRole('button', { name: 'Undo' }));

    expect(await screen.findByText('Put checks.py back.')).toBeInTheDocument();
    expect(restored).toBe('checks.py');
  });

  it('offers_the_starter_notebook_and_example_checks_when_the_lab_has_no_files', async () => {
    const draft = trainingLab(null);
    server.use(
      serveApi(`/api/labs/labs/${labId}`, {
        ...draft,
        versions: draft.versions.map((version) => ({ ...version, files: [] })),
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(facultyNav, editorPath);

    const notebook = await screen.findByRole('link', { name: 'Download starter notebook' });
    expect(notebook).toHaveAttribute('download', 'notebook.ipynb');
    expect(decodeURIComponent(notebook.getAttribute('href') ?? '')).toContain('"nbformat": 4');
    const checks = screen.getByRole('link', { name: 'Download example checks.py' });
    expect(decodeURIComponent(checks.getAttribute('href') ?? '')).toContain('def check_answer(points=2):');
  });
});

describe('lab editor for the lead', () => {
  it('adds_the_starter_files_with_a_solution_in_one_step', async () => {
    const lab = modelLab(null);
    const sent: string[] = [];
    server.use(
      serveApi(`/api/labs/labs/${labId}`, { ...lab, versions: lab.versions.map((version) => ({ ...version, files: [] })) }),
      serveBatches(taught),
      http.put(`*/api/labs/labs/${labId}/versions/1/files/:name`, ({ params }) => {
        sent.push(String(params.name));
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderAs(facultyNav, stepPath('content'));

    await user.click(await screen.findByRole('button', { name: 'Add starter files' }));

    await waitFor(() => {
      expect(sent).toEqual(['notebook.ipynb', 'checks.py', 'solution.ipynb']);
    });
  });

  it('does_not_publish_a_lab_that_is_due_before_it_opens', async () => {
    server.use(serveApi(`/api/labs/labs/${labId}`, modelLab('2026-12-01T04:30:00Z')), serveBatches(taught));
    const { user } = renderAs(facultyNav, stepPath('publish'));

    const due = await screen.findByLabelText('Due');
    await user.clear(due);
    await user.type(due, '2020-01-01T09:00');

    expect(screen.getByText('Choose a time after the lab opens.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Publish to Year 3 Batch 2' })).toBeDisabled();
  });

  it('keeps_a_published_version_read_only_and_offers_a_new_version', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(facultyNav, stepPath('content'));

    expect(await screen.findByText(/Version 1 is published and cannot change/)).toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: 'What does this lab need?' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Save settings' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Remove notebook/ })).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Add files')).not.toBeInTheDocument();
    expect(await screen.findByRole('button', { name: 'Start version 2' })).toBeEnabled();
  });

  it('keeps_unsaved_settings_while_moving_between_the_steps', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, modelLab(null)),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    const { user } = renderAs(facultyNav, stepPath('content'));

    await user.selectOptions(await screen.findByRole('combobox', { name: 'What does this lab need?' }), 'cpu_only');
    await user.click(screen.getByRole('button', { name: /^Test/ }));
    expect(screen.queryByRole('combobox', { name: 'What does this lab need?' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try this lab' })).toBeEnabled();
    await user.click(screen.getByRole('button', { name: /^Content/ }));
    expect(screen.getByRole('combobox', { name: 'What does this lab need?' })).toHaveValue('cpu_only');
  });

  it('shows_the_batches_a_lab_is_published_to_by_name', async () => {
    const lab = trainingLab('2027-01-11T03:30:00Z');
    server.use(
      serveApi(`/api/labs/labs/${labId}`, {
        ...lab,
        assignments: [
          {
            id: 'a1',
            version: 1,
            cohort_id: taught.id,
            capacity: 'ready',
            opens_at: '2027-01-11T03:30:00Z',
            due_at: '2027-01-18T03:30:00Z',
            class_slot: null,
          },
        ],
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(facultyNav, editorPath);

    const table = await screen.findByRole('table', { name: 'Published to' });
    expect(await within(table).findByText('Year 3 Batch 2')).toBeInTheDocument();
    expect(within(table).queryByText(taught.id)).not.toBeInTheDocument();
    expect(within(screen.getByRole('list', { name: 'Steps' })).getByRole('button', { name: /Publish ?\(done\)/ })).toBeInTheDocument();
  });
});

describe('lab editor for a lab teacher', () => {
  const teacherNav: ShellNav = { ...facultyNav, person: { display_name: 'Ravi Kumar', roles: ['Faculty'] } };
  const ravi = { id: '00000000-0000-7000-8000-0000000000f2', display_name: 'Ravi Kumar', role: 'teacher' as const, until: null };

  it('can_publish_to_their_own_batch_but_not_edit_the_lab_or_its_team', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, modelLab('2027-01-11T03:30:00Z', [priya, ravi])),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(teacherNav, editorPath);

    expect(await screen.findByRole('button', { name: 'Publish to Year 3 Batch 2' })).toBeEnabled();
    expect(screen.getByText('Only the lead of this lab can change its team.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start version 2' })).not.toBeInTheDocument();
    expect(screen.queryByRole('form', { name: 'Add a teacher' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Remove Priya/ })).not.toBeInTheDocument();
  });

  it('waits_for_the_lead_when_no_version_is_published_yet', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null, [priya, ravi])),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(teacherNav, editorPath);

    expect(await screen.findByText(/The lead of this lab has not published it yet/)).toBeInTheDocument();
    expect(screen.queryByRole('form', { name: 'Publish' })).not.toBeInTheDocument();
  });
});

describe('teaching team', () => {
  it('lets_an_admin_add_a_lead_with_an_end_date_and_shows_the_roles_in_words', async () => {
    let body: unknown;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z', [])),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      serveApi('/api/people/faculty', { faculty: [{ id: priya.id, display_name: 'Priya Nair' }] }),
      http.put(`*/api/labs/labs/${labId}/team/${priya.id}`, async ({ request }) => {
        body = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderAs(adminNav, stepPath('team'));

    const form = await screen.findByRole('form', { name: 'Add a teacher' });
    await within(form).findByRole('option', { name: 'Priya Nair' });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Faculty member' }), priya.id);
    await user.selectOptions(within(form).getByRole('combobox', { name: 'What will they do?' }), 'lead');
    await user.type(within(form).getByLabelText('Until (optional)'), '2027-04-30');
    await user.click(within(form).getByRole('button', { name: 'Add to the team' }));

    expect(await screen.findByText('Priya Nair is now a lead of LoRA on regional text.')).toBeInTheDocument();
    expect(body).toMatchObject({ role: 'lead' });
    expect((body as { until: string }).until).toMatch(/^2027-04-30T|^2027-04-29T/);
  });

  it('shows_the_refusal_when_the_last_lead_is_removed', async () => {
    const message = 'Choose a new lead first: this lab is published and needs someone to lead it.';
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z', [priya])),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      serveApi('/api/people/faculty', { faculty: [] }),
      http.delete(`*/api/labs/labs/${labId}/team/${priya.id}`, () =>
        HttpResponse.json({ code: 'last_lead', message }, { status: 409 }),
      ),
    );
    const { user } = renderAs(facultyNav, stepPath('team'));

    const team = await screen.findByRole('list', { name: 'Teaching team of LoRA on regional text' });
    expect(within(team).getByText('Lead')).toBeInTheDocument();
    await user.click(await within(team).findByRole('button', { name: 'Remove Priya Nair from LoRA on regional text' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove Priya Nair from LoRA on regional text?' });
    expect(dialog).toHaveTextContent('can no longer edit, publish or grade this lab');
    await user.click(within(dialog).getByRole('button', { name: 'Remove' }));

    expect(await screen.findByText(message)).toBeInTheDocument();
  });

  it('tells_a_lead_who_cannot_look_up_people_what_to_do', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z', [priya])),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.get('*/api/people/faculty', () => HttpResponse.json({ code: 'forbidden', message: 'No.' }, { status: 403 })),
    );
    renderAs(facultyNav, stepPath('team'));

    expect(await screen.findByText(/You cannot look up faculty for this lab/)).toBeInTheDocument();
  });

  it('offers_a_retry_when_the_faculty_list_fails_and_loads_it_on_retry', async () => {
    let calls = 0;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z', [priya])),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.get('*/api/people/faculty', () => {
        calls += 1;
        if (calls === 1) {
          return HttpResponse.json({ code: 'internal', message: 'Down.' }, { status: 500 });
        }
        return HttpResponse.json({ faculty: [] });
      }),
    );
    const { user } = renderAs(facultyNav, stepPath('team'));

    const failure = await screen.findByRole('alert');
    expect(failure).toHaveTextContent('The faculty list could not be loaded');
    await user.click(within(failure).getByRole('button', { name: 'Try again' }));

    await waitFor(() => {
      expect(screen.queryByText('The faculty list could not be loaded')).not.toBeInTheDocument();
    });
    expect(calls).toBe(2);
  });
});

describe('trying a lab version', () => {
  const trialId = '00000000-0000-4000-8000-0000000000c2';

  const stopped = {
    id: trialId,
    version: 1,
    notebook_path: `/notebooks/${trialId}`,
    state: 'stopped',
    checks: [],
    points_earned: 0,
    points_possible: 0,
    reason: 'This lab has no solution.ipynb, so there is nothing to run the hidden checks against.',
    output: [],
    experiments: [],
    started_at: '2026-12-05T05:30:00Z',
    finished_at: '2026-12-05T05:30:01Z',
  };

  it('lets_the_lead_try_a_draft_and_says_why_the_checks_could_not_run', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, {
        ...trainingLab(null),
        trials: [{ version: 1, by: 'Priya Nair', state: 'checked', at: '2026-12-04T05:30:00Z' }],
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
      http.post(`*/api/labs/labs/${labId}/versions/1/trials`, () => HttpResponse.json(stopped, { status: 201 })),
      serveApi(`/api/labs/labs/${labId}/versions/1/trials/${trialId}`, stopped),
    );
    const { user } = renderAs(facultyNav, stepPath('test'));

    const trials = await screen.findByRole('region', { name: 'Trial runs' });
    expect(within(trials).getByText(/Version 1, tried by Priya Nair .*: checked/)).toBeInTheDocument();
    const panel = await screen.findByRole('region', { name: 'Try this lab' });
    await user.click(within(panel).getByRole('button', { name: 'Try this lab' }));

    expect(await within(panel).findByText(/has no solution\.ipynb/)).toBeInTheDocument();
    expect(within(panel).getByRole('link', { name: 'Open the student notebook' })).toHaveAttribute('href', `/notebooks/${trialId}`);
  });

  it('offers_no_trial_to_a_teacher_who_cannot_edit_the_lab', async () => {
    const teacherNav: ShellNav = { ...facultyNav, person: { display_name: 'Ravi Kumar', roles: ['Faculty'] } };
    server.use(
      serveApi(`/api/labs/labs/${labId}`, modelLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      serveBatches(taught),
    );
    renderAs(teacherNav, stepPath('test'));

    expect(await screen.findByText('Only the lead of this lab can try it here.')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Try this lab' })).not.toBeInTheDocument();
  });
});
