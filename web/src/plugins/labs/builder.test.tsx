import { screen, within } from '@testing-library/react';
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

const labId = '00000000-0000-7000-8000-000000000051';

const batchTwo: ClassSlot = {
  id: '00000000-0000-7000-8000-000000000031',
  cohort_id: '00000000-0000-7000-8000-000000000041',
  name: 'Y3 Batch 2',
  starts_at: '2027-01-14T04:30:00Z',
  ends_at: '2027-01-14T05:30:00Z',
};

function trainingLab(publishedAt: string | null): LabDetail {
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
    team: [],
  };
}

function serveCapacity(answer: LabCapacity) {
  return http.get(`*/api/labs/labs/${labId}/versions/1/capacity`, () => HttpResponse.json(answer));
}

const editorPath = `/teaching/labs/${labId}`;

describe('lab builder', () => {
  it('lists_my_labs_and_the_upcoming_class_slots', async () => {
    server.use(
      serveApi('/api/labs/labs', {
        labs: [
          { id: labId, slug: 'G21', title: 'LoRA on regional text', latest_version: 2, latest_published: false, assignments: 1, team: [] },
        ],
      }),
      serveApi('/api/labs/class-slots', { class_slots: [batchTwo] }),
    );
    renderStudio({ plugins, nav: facultyNav, path: '/teaching/labs' });

    const labs = await screen.findByRole('table', { name: 'Your labs' });
    expect(within(labs).getByRole('link', { name: 'G21 · LoRA on regional text' })).toHaveAttribute('href', editorPath);
    expect(within(labs).getByText('Draft')).toBeInTheDocument();
    expect(within(labs).getByText('1 cohort')).toBeInTheDocument();
    const slots = await screen.findByRole('table', { name: 'Upcoming class slots' });
    expect(within(slots).getByText('Y3 Batch 2')).toBeInTheDocument();
  });

  it('creates_a_lab_and_opens_it_in_the_editor', async () => {
    let created: unknown;
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
      http.post('*/api/labs/labs', async ({ request }) => {
        created = await request.json();
        return HttpResponse.json({ id: labId }, { status: 201 });
      }),
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null)),
    );
    const { user, router } = renderStudio({ plugins, nav: facultyNav, path: '/teaching/labs' });

    const form = await screen.findByRole('form', { name: 'New lab' });
    await user.type(within(form).getByRole('textbox', { name: 'Lab id' }), 'G21');
    await user.type(within(form).getByRole('textbox', { name: 'Title' }), 'LoRA on regional text');
    await user.selectOptions(
      within(form).getByRole('combobox', { name: 'What does this lab need?' }),
      'Train a small network as a class (shared GPU slice)',
    );
    await user.click(within(form).getByRole('button', { name: 'Create lab' }));

    expect(await screen.findByRole('heading', { name: 'G21 · LoRA on regional text' })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(editorPath);
    expect(created).toMatchObject({ slug: 'G21', manifest: { rung: 'training_slice', runtime: 'server', memory_mb: 1024 } });
  });

  it('names_the_class_holding_the_slice_and_blocks_publishing_into_it', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null)),
      serveApi('/api/labs/class-slots', { class_slots: [batchTwo] }),
      serveCapacity({
        state: 'conflict',
        conflict: { class_name: 'Y3 Batch 1', lab_title: 'Tiny CNN', starts_at: batchTwo.starts_at, ends_at: batchTwo.ends_at },
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: editorPath });

    const form = await screen.findByRole('form', { name: 'Publish' });
    expect(within(form).getByText(/Choose a class slot/)).toBeInTheDocument();
    await within(form).findByRole('option', { name: /^Y3 Batch 2/ });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Class slot' }), batchTwo.id);

    expect(await within(form).findByText(/reserved for Y3 Batch 1 \(Tiny CNN\)/)).toBeInTheDocument();
    expect(within(form).getByText('Conflict')).toBeInTheDocument();
    expect(within(form).getByRole('textbox', { name: 'Cohort id' })).toHaveValue(batchTwo.cohort_id);
    expect(within(form).getByRole('button', { name: 'Publish version 1' })).toBeDisabled();
  });

  it('shows_the_refusal_when_another_class_took_the_slice_first', async () => {
    const message =
      'The shared training slice is already reserved for Y3 Batch 1 (Tiny CNN) at that time. Choose another class slot, or change this lab to a shared model.';
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab(null)),
      serveApi('/api/labs/class-slots', { class_slots: [batchTwo] }),
      serveCapacity({ state: 'reserved', conflict: null }),
      http.post(`*/api/labs/labs/${labId}/versions/1/assignments`, () =>
        HttpResponse.json({ code: 'capacity_conflict', message }, { status: 409 }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: editorPath });

    const form = await screen.findByRole('form', { name: 'Publish' });
    await within(form).findByRole('option', { name: /^Y3 Batch 2/ });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Class slot' }), batchTwo.id);
    expect(await within(form).findByText('Reserved')).toBeInTheDocument();
    await user.click(within(form).getByRole('button', { name: 'Publish version 1' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent(message);
  });

  it('keeps_a_published_version_read_only_and_offers_a_new_version', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, trainingLab('2027-01-11T03:30:00Z')),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
    );
    renderStudio({ plugins, nav: facultyNav, path: editorPath });

    expect(await screen.findByText(/Version 1 is published and cannot change/)).toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: 'What does this lab need?' })).toBeDisabled();
    expect(screen.queryByRole('button', { name: 'Save manifest' })).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Remove/ })).not.toBeInTheDocument();
    expect(screen.queryByLabelText('Add files')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Start version 2' })).toBeEnabled();
  });

  it('asks_for_the_notebook_and_checks_before_publishing', async () => {
    const draft = trainingLab(null);
    server.use(
      serveApi(`/api/labs/labs/${labId}`, {
        ...draft,
        versions: draft.versions.map((version) => ({ ...version, files: ['notebook.ipynb'] })),
      }),
      serveApi('/api/labs/class-slots', { class_slots: [] }),
    );
    renderStudio({ plugins, nav: facultyNav, path: editorPath });

    expect(await screen.findByText('Upload checks.py before publishing.')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Remove notebook.ipynb' })).toBeEnabled();
    expect(screen.getByRole('button', { name: 'Publish version 1' })).toBeDisabled();
  });
});
