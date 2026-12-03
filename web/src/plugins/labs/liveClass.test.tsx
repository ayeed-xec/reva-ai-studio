import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import { liveClassQuery, type ClassSlot, type LiveClass } from './api';

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Teaching', entries: [{ plugin: 'labs', path: '/teaching/labs', label: 'Labs' }] },
  ],
};

const session = '00000000-0000-7000-8000-000000000031';
const batch = '00000000-0000-7000-8000-000000000041';

const running: ClassSlot = {
  id: session,
  cohort_id: batch,
  name: 'Y3 Batch 1, Thursday lab',
  starts_at: '2020-01-14T04:30:00Z',
  ends_at: '2099-01-14T06:30:00Z',
};

const later: ClassSlot = {
  ...running,
  id: '00000000-0000-7000-8000-000000000032',
  name: 'Y3 Batch 1, next week',
  starts_at: '2098-01-21T04:30:00Z',
  ends_at: '2098-01-21T06:30:00Z',
};

function classOf(overrides: Partial<LiveClass> = {}): LiveClass {
  return {
    class_session: running,
    running: true,
    on_class_list: 4,
    here_now: 2,
    not_signed_in: 1,
    done: 1,
    working: 1,
    stuck: 1,
    waiting_for_model: 3,
    answer_length: { usual: 128, for_class: null, current: 128 },
    students: [
      { roll_number: 'R002', name: 'Kabir Shah', here: true, model_requests: 11, progress: 'stuck', graded_labs: 1, labs: 2 },
      { roll_number: 'R003', name: 'Meera Nair', here: false, model_requests: 0, progress: 'working', graded_labs: 0, labs: 2 },
      { roll_number: 'R001', name: 'Diya Patel', here: true, model_requests: 6, progress: 'done', graded_labs: 2, labs: 2 },
      { roll_number: 'R999', name: 'Not Yet', here: false, model_requests: 0, progress: 'not_signed_in', graded_labs: 0, labs: 0 },
    ],
    ...overrides,
  };
}

function figure(label: string) {
  return screen.getByText(label, { selector: 'dt' }).nextElementSibling;
}

const livePath = `/api/labs/class-slots/${session}/live`;
const livePage = `/teaching/class-sessions/${session}/live`;

describe('live class view', () => {
  it('shows_who_is_here_and_how_each_student_is_doing_in_plain_words', async () => {
    server.use(serveApi(livePath, classOf()));
    renderStudio({ plugins, nav: facultyNav, path: livePage });

    expect(await screen.findByRole('heading', { name: 'Live class: Y3 Batch 1, Thursday lab' })).toBeInTheDocument();
    expect(figure('Students here now')).toHaveTextContent('2 of 4');
    expect(figure('Done')).toHaveTextContent('1');
    expect(figure('Working')).toHaveTextContent('1');
    expect(figure('Stuck')).toHaveTextContent('1');
    expect(figure('Waiting for the model')).toHaveTextContent('3');
    const table = screen.getByRole('table', { name: 'Students in this class' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows[0]).toHaveTextContent('Kabir Shah');
    expect(rows[0]).toHaveTextContent('Stuck');
    expect(rows[0]).toHaveTextContent('1 of 2 labs graded');
    expect(rows[0]).toHaveTextContent('11');
    expect(rows[3]).toHaveTextContent('Not signed in yet');
  });

  it('refreshes_every_fifteen_seconds', () => {
    expect(liveClassQuery(session).refetchInterval).toBe(15_000);
  });

  it('tells_the_teacher_what_to_do_when_the_class_list_is_empty', async () => {
    server.use(serveApi(livePath, classOf({ students: [], on_class_list: 0, here_now: 0, not_signed_in: 0, done: 0, working: 0, stuck: 0 })));
    renderStudio({ plugins, nav: facultyNav, path: livePage });

    expect(await screen.findByText('No students on this class list yet')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open my classes' })).toHaveAttribute('href', '/batches');
  });

  it('says_so_when_the_teacher_does_not_teach_this_class', async () => {
    server.use(failApi(livePath, 403, 'You do not teach this batch. Ask the AI Lab administrators to add you.'));
    renderStudio({ plugins, nav: facultyNav, path: livePage });

    expect(await screen.findByText(/does not include this area of the studio/)).toBeInTheDocument();
  });

  it('gives_the_class_a_longer_answer_length_and_says_what_it_means', async () => {
    let sent: unknown = null;
    server.use(
      serveApi(livePath, classOf()),
      http.put(`*/api/labs/class-slots/${session}/answer-length`, async ({ request }) => {
        sent = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: livePage });

    await screen.findByRole('form', { name: 'Answer length for this class' });
    expect(screen.getByRole('button', { name: 'Save answer length' })).toBeDisabled();
    await user.selectOptions(screen.getByRole('combobox', { name: 'Answer length for this class' }), 'About 380 words');
    await user.click(screen.getByRole('button', { name: 'Save answer length' }));

    await waitFor(() => {
      expect(sent).toEqual({ answer_tokens: 512 });
    });
    expect(await screen.findByText('This class now gets answers of about 380 words.')).toBeInTheDocument();
  });

  it('offers_to_go_back_to_the_usual_length_once_it_was_changed', async () => {
    let restored = false;
    server.use(
      serveApi(livePath, classOf({ answer_length: { usual: 128, for_class: 512, current: 512 } })),
      http.delete(`*/api/labs/class-slots/${session}/answer-length`, () => {
        restored = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: livePage });

    await user.click(await screen.findByRole('button', { name: 'Back to the usual length' }));

    await waitFor(() => {
      expect(restored).toBe(true);
    });
  });

  it('explains_a_refused_answer_length_in_one_sentence', async () => {
    server.use(
      serveApi(livePath, classOf()),
      http.put(`*/api/labs/class-slots/${session}/answer-length`, () =>
        HttpResponse.json({ code: 'answer_length_refused', message: 'That answer length is more than the studio allows.' }, { status: 422 }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: livePage });

    await screen.findByRole('form', { name: 'Answer length for this class' });
    await user.selectOptions(screen.getByRole('combobox', { name: 'Answer length for this class' }), 'About 770 words');
    await user.click(screen.getByRole('button', { name: 'Save answer length' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('That answer length is more than the studio allows.');
  });
});

describe('class sessions on the labs page', () => {
  it('opens_the_live_view_only_for_a_session_that_is_running', async () => {
    server.use(
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi('/api/labs/class-slots', { class_slots: [running, later] }),
      serveApi('/api/people/teaching/cohorts', {
        cohorts: [{ id: batch, name: 'Year 3 Batch 1', programme: null, year_of_study: 3, enrolled: 40, faculty: [] }],
      }),
    );
    renderStudio({ plugins, nav: facultyNav, path: '/teaching/labs' });

    const link = await screen.findByRole('link', { name: 'Open live view of Y3 Batch 1, Thursday lab' });
    expect(link).toHaveAttribute('href', livePage);
    expect(screen.getAllByRole('link', { name: /Open live view/ })).toHaveLength(1);
    expect(screen.getByText('Opens when the session starts')).toBeInTheDocument();
  });
});
