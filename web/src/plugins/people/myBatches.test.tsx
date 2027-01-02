import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { CohortSummary, RosterReport } from './api';

const priya = { id: '0190d1a0-0000-7000-8000-0000000000f1', display_name: 'Priya Nair', role: 'teacher' as const, until: null };
const ravi = { id: '0190d1a0-0000-7000-8000-0000000000f2', display_name: 'Ravi Kumar', role: 'teacher' as const, until: null };

const batch: CohortSummary = {
  id: '0190d1a0-0000-7000-8000-0000000000b1',
  name: 'Year 3 Batch 1',
  programme: 'CSE AIML',
  year_of_study: 3,
  enrolled: 1,
  faculty: [priya, ravi],
};

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [{ title: 'Teaching', entries: [{ plugin: 'people', path: '/batches', label: 'My batches' }] }],
};

const lab = { id: 'lab-1', slug: 'G21', title: 'LoRA on regional text', latest_version: 1, latest_published: true, assignments: 1, team: [priya] };
const labDetail = {
  id: lab.id,
  slug: lab.slug,
  title: lab.title,
  summary: '',
  versions: [],
  team: [{ ...priya, role: 'lead' as const }],
  assignments: [
    { id: 'a1', version: 1, cohort_id: batch.id, capacity: 'ready', opens_at: '2027-01-11T03:30:00Z', due_at: '2999-01-18T12:30:00Z', class_slot: null },
  ],
};
const classList = 'roll_number,name,email\nR23CS0103,Arjun Gowda,arjun.gowda@example.edu\n';
const clean: RosterReport = { rows: 1, added: 1, updated: 0, unchanged: 1, not_in_file: 0, errors: [] };
const assistantNav: ShellNav = { ...facultyNav, person: { display_name: 'Ravi Kumar', roles: ['Faculty'] } };

describe('my batches', () => {
  beforeEach(() => {
    server.use(
      serveApi('/api/labs/labs', { labs: [lab] }),
      serveApi(`/api/labs/labs/${lab.id}`, labDetail),
      serveApi('/api/people/teaching/cohorts', { cohorts: [batch] }),
      serveApi(`/api/people/teaching/cohorts/${batch.id}`, {
        cohort: batch,
        enrolments: [{ roll_number: 'R23CS0101', display_name: 'Diya Patel', email: 'diya.patel@example.edu' }],
      }),
    );
  });

  it('lists_the_batches_the_faculty_member_teaches', async () => {
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    const table = await screen.findByRole('list', { name: 'My batches' });
    const rows = screen.getAllByRole('link', { name: 'Year 3 Batch 1' }).map((link) => link.closest('li') ?? table);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('Year 3 Batch 1');
    expect(rows[0]).toHaveTextContent('Priya Nair');
    expect(rows[0]).toHaveTextContent('Ravi Kumar');
    expect(await within(rows[0] ?? table).findByText('LoRA on regional text')).toBeInTheDocument();
    expect(rows[0]).toHaveTextContent('Next dueFri, 18 Jan');
    expect(rows[0]).toHaveTextContent('Students1');
    expect(rows[0]).toHaveTextContent('Labs1');
  });

  it('opens_the_roster_of_a_batch', async () => {
    const { user } = renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    await user.click(await screen.findByRole('link', { name: 'Year 3 Batch 1' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.getByText('CSE AIML, year 3, 1 student. Taught by Priya Nair, Ravi Kumar.')).toBeInTheDocument();
    const students = screen.getByRole('table', { name: 'Students in Year 3 Batch 1' });
    expect(within(students).getAllByRole('cell').map((cell) => cell.textContent)).toEqual([
      'Diya Pateldiya.patel@example.edu',
      'R23CS0101',
      'Remove',
    ]);
  });

  it('shows_mentors_how_much_of_each_notebook_the_ai_wrote_and_the_answers', async () => {
    server.use(
      serveApi(`/api/chat/notebook-ai/batches/${batch.id}/usage`, {
        students: [
          {
            student_id: '0190d1a0-0000-7000-8000-0000000000s1',
            display_name: 'Diya Patel',
            roll_number: 'R23CS0101',
            ai_written: 2,
            total: 8,
            suggested: 3,
            accepted: 2,
            experiments: [],
            answers: [
              {
                experiment_id: '0190d1a0-0000-7000-8000-0000000000e1',
                question: 'Why divide by len?',
                answer: 'To average.',
                created_at: '2027-01-11T04:00:00Z',
              },
            ],
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    const table = await screen.findByRole('table', { name: 'AI-written notebook cells in Year 3 Batch 1' });
    expect(within(table).getByText('Diya Patel').closest('td')).toHaveTextContent('Diya PatelR23CS0101');
    expect(within(table).getByText('2 of 3 suggested')).toBeInTheDocument();
    expect(within(table).getByText('2 of 8 (25%)')).toBeInTheDocument();
    expect(screen.getByText(/advisory only/)).toBeInTheDocument();
    expect(within(table).getByText('To average.')).toBeInTheDocument();
  });

  it('hides_the_ai_written_section_from_someone_who_does_not_teach_the_batch', async () => {
    server.use(failApi(`/api/chat/notebook-ai/batches/${batch.id}/usage`, 403, 'Only mentors of this batch can see this.'));
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.queryByText('AI-written notebook cells')).not.toBeInTheDocument();
  });

  it('lets_a_teacher_make_the_chat_tutor_of_a_batch_strict', async () => {
    const sent: unknown[] = [];
    server.use(
      http.put('*/api/chat/tutoring/batches/:batch', async ({ request, params }) => {
        sent.push([params.batch, await request.json()]);
        return HttpResponse.json({ strictness: 'strict', can_set: true });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    const strictness = await screen.findByRole('group', { name: 'Chat tutor strictness for Year 3 Batch 1' });
    expect(within(strictness).getByRole('radio', { name: 'Standard' })).toBeChecked();
    await user.click(within(strictness).getByRole('radio', { name: 'Strict' }));

    expect(await screen.findByText('The chat tutor for Year 3 Batch 1 is now strict.')).toBeInTheDocument();
    expect(sent).toEqual([[batch.id, { strictness: 'strict' }]]);
    expect(within(strictness).getByRole('radio', { name: 'Strict' })).toBeChecked();
  });

  it('shows_the_tutor_setting_without_a_control_to_someone_who_cannot_change_it', async () => {
    server.use(serveApi(`/api/chat/tutoring/batches/${batch.id}`, { strictness: 'relaxed', can_set: false }));
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByText(/Explains, works examples/)).toBeInTheDocument();
    expect(screen.queryByRole('group', { name: /Chat tutor strictness/ })).not.toBeInTheDocument();
  });

  it('shows_loading_while_the_batches_are_fetched', async () => {
    server.use(holdApi('/api/people/teaching/cohorts'));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByText('Loading your batches')).toBeInTheDocument();
  });

  it('says_when_no_batch_is_assigned_yet', async () => {
    server.use(serveApi('/api/people/teaching/cohorts', { cohorts: [] }));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByRole('heading', { name: 'You are not in a batch yet' })).toBeInTheDocument();
  });

  it('explains_how_to_get_a_batch_when_there_is_none', async () => {
    server.use(serveApi('/api/people/teaching/cohorts', { cohorts: [] }));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByText(/The AI Lab administrators add teachers to batches/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Ask the AI Lab to add you' })).toBeInTheDocument();
  });

  it('lets_a_teacher_import_the_class_list_after_a_check_and_refreshes_the_students', async () => {
    const sent: unknown[] = [];
    server.use(
      http.post('*/api/people/teaching/cohorts/:cohort/roster/preview', async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json(clean);
      }),
      http.post('*/api/people/teaching/cohorts/:cohort/roster', async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json(clean);
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    await user.upload(await screen.findByLabelText('Class list (CSV)'), new File([classList], 'class.csv', { type: 'text/csv' }));
    expect(await screen.findByRole('region', { name: 'Check result' })).toHaveTextContent('1 new student');
    await user.click(screen.getByRole('button', { name: 'Import class list' }));

    expect(await screen.findByText('Imported class.csv into Year 3 Batch 1: 1 new student, 0 updated.')).toBeInTheDocument();
    expect(sent).toEqual([{ csv: classList }, { csv: classList }]);
  });

  it('shows_the_refusal_in_one_sentence_when_the_import_is_not_allowed', async () => {
    server.use(
      http.post('*/api/people/teaching/cohorts/:cohort/roster/preview', () =>
        HttpResponse.json(
          { code: 'not_assigned', message: 'You are not assigned to this batch. If you teach it, ask the AI Lab administrators to assign you.' },
          { status: 403 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    await user.upload(await screen.findByLabelText('Class list (CSV)'), new File([classList], 'class.csv', { type: 'text/csv' }));

    expect(await screen.findByText(/You are not assigned to this batch/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import class list' })).toBeDisabled();
  });

  it('shows_a_teaching_assistant_the_class_list_without_the_import', async () => {
    server.use(
      serveApi(`/api/people/teaching/cohorts/${batch.id}`, {
        cohort: { ...batch, faculty: [priya, { ...ravi, role: 'teaching_assistant' }] },
        enrolments: [{ roll_number: 'R23CS0101', display_name: 'Diya Patel', email: 'diya.patel@example.edu' }],
      }),
    );
    renderStudio({ plugins, nav: assistantNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('table', { name: 'Students in Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.getByText(/You can see this class list but not change it/)).toBeInTheDocument();
    expect(screen.queryByLabelText('Class list (CSV)')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Import class list' })).not.toBeInTheDocument();
  });

  it('counts_the_students_and_asks_for_the_class_list_when_there_are_none', async () => {
    server.use(serveApi(`/api/people/teaching/cohorts/${batch.id}`, { cohort: { ...batch, enrolled: 0 }, enrolments: [] }));
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { name: 'No students yet' })).toBeInTheDocument();
    expect(screen.getByText('Choose your class list (CSV) above to add the students of this batch.')).toBeInTheDocument();
  });

  it('shows_the_student_count_and_the_labs_published_to_the_batch', async () => {
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { name: '1 student' })).toBeInTheDocument();
    const labs = await screen.findByRole('list', { name: 'Labs published to Year 3 Batch 1' });
    expect(within(labs).getByText('LoRA on regional text')).toBeInTheDocument();
  });

  it('shows_the_first_labs_of_a_long_list_and_the_rest_on_request', async () => {
    const assignment = labDetail.assignments[0];
    server.use(
      serveApi(`/api/labs/labs/${lab.id}`, {
        ...labDetail,
        assignments: Array.from({ length: 8 }, (_, place) => ({
          ...assignment,
          id: `a${String(place)}`,
          due_at: `2999-01-${String(18 + place)}T12:30:00Z`,
        })),
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    const labs = await screen.findByRole('list', { name: 'Labs published to Year 3 Batch 1' });
    expect(within(labs).getAllByRole('listitem')).toHaveLength(6);
    await user.click(screen.getByRole('button', { name: 'Show all 8 labs' }));
    expect(within(labs).getAllByRole('listitem')).toHaveLength(8);
  });

  it('offers_to_publish_a_lab_when_none_is_published_to_the_batch', async () => {
    server.use(serveApi('/api/labs/labs', { labs: [] }));
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByText('No lab is published to this batch yet.')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Publish a lab' })).toHaveAttribute('href', '/teaching/labs');
  });

  it('leaves_out_the_labs_when_the_person_cannot_see_labs', async () => {
    server.use(http.get('*/api/labs/labs', () => HttpResponse.json({ code: 'forbidden', message: 'No.' }, { status: 403 })));
    renderStudio({ plugins, nav: assistantNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('table', { name: 'Students in Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Labs' })).not.toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Labs published to Year 3 Batch 1' })).not.toBeInTheDocument();
  });

  it('offers_retry_when_the_batches_cannot_be_loaded', async () => {
    server.use(failApi('/api/people/teaching/cohorts', 503, 'The people records could not be read or saved.'));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByRole('alert')).toHaveTextContent('The people records could not be read or saved.');
  });

  it('denies_a_batch_the_faculty_member_does_not_teach', async () => {
    server.use(
      failApi(
        `/api/people/teaching/cohorts/${batch.id}`,
        403,
        'You are not assigned to this batch. If you teach it, ask the AI Lab administrators to assign you.',
      ),
    );
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/batches' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'My batches' })).not.toBeInTheDocument();
  });
});
