import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { facultyNav, learnerNav, liveAdminNav, r0StudentNav, researcherNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

const home = { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] };

const backupAdminNav = {
  ...liveAdminNav,
  sections: liveAdminNav.sections.map((section) =>
    section.title === 'Administration'
      ? { ...section, entries: [...section.entries, { plugin: 'admin', path: '/admin/backups', label: 'Backups' }] }
      : section,
  ),
};

function inDays(days: number) {
  return new Date(Date.now() + days * 24 * 60 * 60 * 1000).toISOString();
}

function blockTitles() {
  return within(screen.getByRole('main'))
    .getAllByRole('heading', { level: 2 })
    .map((heading) => heading.textContent);
}

function card(name: string) {
  return screen.findByRole('region', { name });
}

describe('role homes', () => {
  it('shows_an_admin_what_needs_them_now', async () => {
    server.use(
      serveApi('/api/people/grants/approvals', {
        requests: [
          {
            id: 'r1',
            student_id: 's1',
            student_name: 'Meera Rao',
            batch: 'CSE 3A',
            needs_support: true,
            hours: 4,
            slice_gb: 10,
            reason: 'Final project',
            status: 'endorsed',
            requested_at: '2026-12-01T09:00:00Z',
            endorsed_by: 'Priya Nair',
            endorsed_at: '2026-12-01T10:00:00Z',
            granted_hours: null,
            expires_at: null,
            decided_at: null,
            decision_note: null,
          },
        ],
      }),
      serveApi('/api/monitoring/alerts', {
        checked_at: '2026-12-01T09:00:00Z',
        alerts: [
          {
            id: 'a1',
            rule: 'gpu_temperature',
            subject: 'worker-2 GPU 0',
            threshold: 85,
            latest_value: 91,
            peak_value: 92,
            fired_at: '2026-12-01T08:50:00Z',
            last_seen_at: '2026-12-01T09:00:00Z',
            acknowledged_at: null,
          },
        ],
        cluster: [
          {
            name: 'KubePodCrashLooping',
            severity: 'warning',
            summary: 'A pod keeps restarting.',
            since: '2026-12-01T08:40:00Z',
          },
        ],
        cluster_problem: null,
      }),
    );
    renderStudio({ plugins, nav: liveAdminNav });

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Lakshmi' })).toBeInTheDocument();
    const requests = await card('Requests to approve');
    expect(await within(requests).findByText('1 person is waiting for GPU time.')).toBeInTheDocument();
    expect(within(requests).getByRole('link', { name: /Meera Rao/ })).toHaveAttribute('href', '/admin/requests');
    expect(within(requests).getByText('Faculty agreed')).toBeInTheDocument();
    const alerts = await card('Alerts');
    expect(await within(alerts).findByText('2 firing')).toBeInTheDocument();
    expect(within(alerts).getByText('GPU running hot')).toBeInTheDocument();
    expect(within(alerts).getByText('A pod keeps restarting.')).toBeInTheDocument();
    expect(screen.getByText('2 warnings: GPU running hot on worker-2 GPU 0 and 1 more')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: '→ Open alerts' })).toHaveAttribute('href', '/admin/monitoring#alerts');
    const gpus = await card('GPUs right now');
    expect(await within(gpus).findByText('3 of 6 in use (2 serving models) · 3 free')).toBeInTheDocument();
    expect(await card('Connections')).toBeInTheDocument();
    expect(await card('Training queue')).toBeInTheDocument();
    const hero = await card('Today in the studio');
    expect(await within(hero).findByText('1 request is waiting for you')).toBeInTheDocument();
    expect(within(hero).getByRole('link', { name: 'Review requests' })).toHaveAttribute('href', '/admin/requests');
    expect(within(hero).getByText('Requests waiting')).toBeInTheDocument();
  });

  it('counts_a_missing_router_but_not_an_unset_hugging_face_token_as_a_connection_to_fix', async () => {
    server.use(
      serveApi('/api/settings/connections', {
        cards: [
          {
            connection: 'student_router',
            address: null,
            address_from: 'missing',
            saved: null,
            token: { from: 'missing', set: null },
                  },
          {
            connection: 'hugging_face',
            address: null,
            address_from: 'missing',
            saved: null,
            token: { from: 'missing', set: null },
                  },
        ],
      }),
    );
    renderStudio({ plugins, nav: liveAdminNav });

    const connections = await card('Connections');
    expect(await within(connections).findByText('1 to fix')).toBeInTheDocument();
    expect(within(connections).getByText('Student model server')).toBeInTheDocument();
    expect(within(connections).queryByText('Hugging Face')).toBeNull();
  });

  it('walks_an_admin_through_setting_up_a_class', async () => {
    server.use(
      serveApi('/api/people/cohorts', {
        cohorts: [{ id: 'b1', name: 'CSE 3A', programme: null, year_of_study: 3, enrolled: 40, faculty: [] }],
      }),
    );
    renderStudio({ plugins, nav: liveAdminNav });

    const guide = await card('Set up a class');
    expect(await within(guide).findByText('4 of 6 done')).toBeInTheDocument();
    const steps = within(guide).getAllByRole('listitem');
    expect(steps.map((step) => step.querySelector('span.font-semibold')?.textContent)).toEqual([
      'Add people (done)',
      'Create a batch (done)',
      'Import students (done)',
      'Assign faculty (next step)',
      'Fill in the help contact',
      'Name an emergency administrator (done)',
    ]);
    expect(steps[3]).toHaveAttribute('aria-current', 'step');
    expect(within(guide).getByRole('link', { name: 'Assign faculty' })).toHaveAttribute('href', '/admin/batches/b1');
  });

  it('asks_an_admin_to_get_an_emergency_administrator_named', async () => {
    server.use(
      serveApi('/api/settings/sign-in', {
        redirect_uri: 'https://studio.example.edu/api/auth/oidc/callback',
        emergency_admin: null,
        now: { method: 'local', source: 'file', turned_on: null, failed_to_start: false },
        file: null,
        draft: null,
        rules: {
          accepted_domains: ['reva.edu.in', 'race.reva.edu.in'],
          default_role: 'inference_only',
          roles: [{ key: 'inference_only', name: 'Inference only' }],
          groups: [],
          file_groups: [],
        },
      }),
    );
    renderStudio({ plugins, nav: liveAdminNav });

    const guide = await card('Set up a class');
    expect(await within(guide).findByText('Name an emergency administrator')).toBeInTheDocument();
    expect(within(guide).getByText(/ask IT to add one/)).toBeInTheDocument();
    expect(within(guide).getByText('Six steps from an empty studio to a class that can start its labs.')).toBeInTheDocument();
  });

  it('warns_an_admin_when_email_is_not_set_up', async () => {
    server.use(
      serveApi('/api/notifications/preferences', {
        channel: 'email',
        teams_channel: null,
        quiet_hours: null,
        utc_offset_minutes: 330,
        teams_channels: [],
        email_ready: false,
      }),
    );
    renderStudio({ plugins, nav: liveAdminNav });

    const warning = await screen.findByText(/Email is not set up, so nobody receives email notifications/);
    expect(warning).toHaveTextContent('Ask IT to set it up in the server configuration file');
    expect(screen.getByRole('link', { name: '→ See sent notifications' })).toHaveAttribute(
      'href',
      '/admin/notifications/deliveries',
    );
  });

  it('says_nothing_about_email_to_an_admin_when_it_works', async () => {
    renderStudio({ plugins, nav: liveAdminNav });

    await card('Set up a class');
    expect(screen.queryByText(/Email is not set up/)).not.toBeInTheDocument();
  });

  it.each([
    ['stale', "The newest successful backup is more than 26 hours old, so last night's backup did not run or did not finish"],
    ['failed', "The last backup failed, so the studio's newest data is not backed up"],
  ])('warns_an_admin_when_the_backups_are_%s', async (state, warning) => {
    server.use(serveApi('/api/admin/backups', { state, warning, last_success: null, runs: [] }));
    renderStudio({ plugins, nav: backupAdminNav });

    expect(await screen.findByText(`1 warning: ${warning}`)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: '→ Open backups' })).toHaveAttribute('href', '/admin/backups');
  });

  it('says_nothing_about_backups_to_an_admin_when_last_nights_ran', async () => {
    server.use(serveApi('/api/admin/backups', { state: 'fresh', warning: null, last_success: null, runs: [] }));
    renderStudio({ plugins, nav: backupAdminNav });

    await card('Set up a class');
    expect(screen.queryByRole('link', { name: '→ Open backups' })).not.toBeInTheDocument();
  });

  it('does_not_ask_about_backups_for_an_admin_who_may_not_see_them', async () => {
    let asked = false;
    server.use(
      http.get('*/api/admin/backups', () => {
        asked = true;
        return HttpResponse.json({}, { status: 403 });
      }),
    );
    renderStudio({ plugins, nav: liveAdminNav });

    await card('Set up a class');
    expect(asked).toBe(false);
  });

  it('shows_faculty_their_grading_drafts_and_next_class', async () => {
    server.use(
      serveApi('/api/grading/assignments', {
        assignments: [
          {
            assignment_id: 'g1',
            lab_id: 'l1',
            batch_id: 'b1',
            due_at: inDays(-1),
            title: 'Linear regression',
            time_limit_seconds: 600,
            points_possible: 10,
            released_at: null,
            students: 40,
            enrolled: 40,
            waiting: 12,
            can_release: true,
            can_extend: true,
          },
        ],
      }),
      serveApi('/api/labs/labs', {
        labs: [
          {
            id: 'l2',
            slug: 'cnn',
            title: 'Image classifier',
            latest_version: 2,
            latest_published: false,
            assignments: 0,
            team: [],
            batches: [],
          },
        ],
      }),
      serveApi('/api/labs/class-slots', {
        class_slots: [{ id: 'c1', cohort_id: 'b1', name: 'CSE 3A lab hour', starts_at: inDays(1), ends_at: inDays(1.05) }],
      }),
    );
    renderStudio({ plugins, nav: facultyNav });

    const grading = await card('Work to grade');
    expect(await within(grading).findByText('12 submissions are waiting for you.')).toBeInTheDocument();
    expect(within(grading).getByRole('link', { name: /Linear regression/ })).toHaveAttribute('href', '/grading/review/g1');
    const drafts = await card('Labs to publish');
    expect(await within(drafts).findByRole('link', { name: /Image classifier/ })).toHaveAttribute('href', '/teaching/labs/l2');
    const next = await card('Next class');
    expect(await within(next).findByText(/CSE 3A lab hour/)).toBeInTheDocument();
    const guide = await card('Run a lab with your class');
    expect(await within(guide).findByText('1 of 3 done')).toBeInTheDocument();
    expect(within(guide).getByRole('link', { name: 'Publish a lab' })).toHaveAttribute('href', '/teaching/labs/l2');
    const hero = await card('Your next class');
    expect(within(hero).getByText('CSE 3A lab hour')).toBeInTheDocument();
    expect(within(hero).getByRole('link', { name: 'Open the class page' })).toHaveAttribute(
      'href',
      '/teaching/class-sessions/c1/live',
    );
    expect(await within(hero).findByText('12')).toBeInTheDocument();
    expect(screen.getByRole('navigation', { name: 'Quick links' })).toBeInTheDocument();
  });

  it('shows_a_student_their_labs_with_due_dates_but_no_gpu_time_request', async () => {
    server.use(
      serveApi('/api/labs/assigned', {
        labs: [
          {
            assignment_id: 'a1',
            slug: 'regression',
            title: 'Linear regression',
            version: 1,
            rung: 'cpu_only',
            runtime: 'browser',
            opens_at: inDays(-3),
            due_at: inDays(1),
            class_slot: null,
            lab_id: 'l1',
            cohort_id: 'b1',
            batch_name: 'CSE 3A',
            status: 'not_started',
          },
        ],
      }),
      serveApi('/api/people/grants/mine', {
        balance: { granted_minutes: 240, used_minutes: 90, remaining_minutes: 150, next_expiry: null },
        requests: [],
      }),
    );
    renderStudio({ plugins, nav: learnerNav });

    const labs = await card('My labs');
    const lab = await within(labs).findByRole('link', { name: /Linear regression/ });
    expect(lab).toHaveAttribute('href', '/labs/a1');
    expect(within(lab).getByText('Due soon')).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'My GPU time' })).not.toBeInTheDocument();
    const guide = await card('Do your next lab: Linear regression');
    expect(within(guide).getByRole('link', { name: 'Open the lab' })).toHaveAttribute('href', '/labs/a1');
    expect(within(guide).getByRole('link', { name: 'Submit your work' })).toHaveAttribute('href', '/grading/assignments/a1');
    expect(screen.queryByRole('region', { name: 'Work to grade' })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Requests to approve' })).not.toBeInTheDocument();
    const hero = await card('Your next lab');
    expect(within(hero).getByText('Linear regression')).toBeInTheDocument();
    expect(within(hero).getByRole('link', { name: 'Open this lab' })).toHaveAttribute('href', '/labs/a1');
  });

  it('does_not_ask_for_grades_from_the_hero_when_grading_is_not_open_to_the_student', async () => {
    let askedGrades = false;
    const labsOnly: ShellNav = {
      person: { display_name: 'Asha Kumar', roles: ['Student'] },
      sections: [home, { title: 'Learn', entries: [{ plugin: 'labs', path: '/labs', label: 'My labs' }] }],
    };
    server.use(
      serveApi('/api/labs/assigned', { labs: [] }),
      http.get('*/api/grading/my/assignments', () => {
        askedGrades = true;
        return HttpResponse.json({ assignments: [] });
      }),
    );
    renderStudio({ plugins, nav: labsOnly });

    const hero = await card('Your next lab');
    expect(await within(hero).findByText('No labs yet')).toBeInTheDocument();
    expect(within(hero).queryByText('Grades released')).not.toBeInTheDocument();
    await new Promise((resolve) => setTimeout(resolve, 100));
    expect(askedGrades).toBe(false);
  });

  it('shows_a_researcher_their_bookings_and_runs', async () => {
    server.use(
      serveApi('/api/booking/researcher/board', {
        read_at: '2026-12-01T09:00:00Z',
        pool: 'researcher',
        slot_minutes: 60,
        available_minutes: 600,
        borrow_from: null,
        days: [],
        slices: [],
        bookings: [],
      }),
      serveApi('/api/queue/board', {
        jobs: [],
        windows: [],
        images: [],
        pool_shares: 4,
        max_run_hours: 12,
        checkpoint_base: '/checkpoints',
        free_shares: 2,
        cluster_reachable: true,
      }),
    );
    renderStudio({ plugins, nav: researcherNav });

    const bookings = await card('My GPU bookings');
    expect(await within(bookings).findByText('Nothing booked. You have 10 h of GPU hours to book.')).toBeInTheDocument();
    expect(within(bookings).getByRole('link', { name: 'Book a GPU' })).toHaveAttribute('href', '/research');
    expect(await card('My training jobs')).toBeInTheDocument();
    const runs = await card('My fine-tune runs');
    expect(await within(runs).findByRole('link', { name: 'Start a fine-tune run' })).toHaveAttribute(
      'href',
      '/finetune/new',
    );
    expect(blockTitles()).toEqual(['Your projects']);
  });

  it('hides_the_fine_tune_card_when_there_is_nowhere_to_run', async () => {
    server.use(
      serveApi('/api/finetune/run-options', {
        scope: 'research',
        templates: [],
        models: [],
        bookings: [],
        class: null,
        can_open_lab_windows: false,
        aidaptiv: null,
      }),
    );
    renderStudio({ plugins, nav: researcherNav });

    expect(await card('My GPU bookings')).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByRole('region', { name: 'My fine-tune runs' })).not.toBeInTheDocument();
    });
    expect(screen.queryByRole('link', { name: 'Start a fine-tune run' })).not.toBeInTheDocument();
  });

  it('gives_a_person_with_two_roles_one_block_per_role', async () => {
    const nav: ShellNav = {
      person: { display_name: 'Priya Nair', roles: ['Faculty', 'Researcher'] },
      sections: [...facultyNav.sections, ...researcherNav.sections.slice(1)],
    };
    server.use(failApi('/api/booking/researcher/board', 403, 'no'), failApi('/api/queue/board', 403, 'no'));
    renderStudio({ plugins, nav });

    expect(await screen.findByText('Faculty and Researcher workspace')).toBeInTheDocument();
    await card('Work to grade');
    expect(blockTitles()).toEqual(['Your teaching', 'Your projects']);
  });

  it('shows_management_the_studio_at_a_glance_with_a_link_to_the_weekly_summary', async () => {
    const asked: string[] = [];
    server.use(
      http.get('*/api/insights/overview', ({ request }) => {
        asked.push(new URL(request.url).search);
        return HttpResponse.json({
          from: '2026-11-29',
          to: '2026-12-05',
          totals: { active_users: 42, new_users: 3, sessions: 118, gpu_hours: 12.25, chat_turns: 300, requests: 940 },
          series: [],
          retention: [],
        });
      }),
    );
    const nav: ShellNav = {
      person: { display_name: 'Meera Iyer', roles: ['Management'] },
      sections: [home, { title: 'Insights', entries: [{ plugin: 'insights', path: '/insights', label: 'Insights' }] }],
    };
    renderStudio({ plugins, nav });

    expect(await screen.findByRole('heading', { level: 2, name: 'Studio at a glance' })).toBeInTheDocument();
    expect(await screen.findByText('42')).toBeInTheDocument();
    expect(screen.getByText('118')).toBeInTheDocument();
    expect(screen.getByText('12.3')).toBeInTheDocument();
    expect(screen.getByText('940')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Read the weekly summary' })).toHaveAttribute('href', '/insights?tab=summary');
    expect(asked[0]).toMatch(/from=\d{4}-\d{2}-\d{2}&to=\d{4}-\d{2}-\d{2}/);
  });

  it('offers_a_retry_when_the_studio_figures_fail_and_shows_them_after_it', async () => {
    let calls = 0;
    server.use(
      http.get('*/api/insights/overview', () => {
        calls += 1;
        if (calls === 1) {
          return HttpResponse.json({ code: 'internal', message: 'Down.' }, { status: 500 });
        }
        return HttpResponse.json({
          from: '2026-11-29',
          to: '2026-12-05',
          totals: { active_users: 42, new_users: 3, sessions: 118, gpu_hours: 12.25, chat_turns: 300, requests: 940 },
          series: [],
          retention: [],
        });
      }),
    );
    const nav: ShellNav = {
      person: { display_name: 'Meera Iyer', roles: ['Management'] },
      sections: [home, { title: 'Insights', entries: [{ plugin: 'insights', path: '/insights', label: 'Insights' }] }],
    };
    const { user } = renderStudio({ plugins, nav });

    const failure = await screen.findByRole('alert', {}, { timeout: 5000 });
    expect(failure).toHaveTextContent('The figures could not be loaded');
    await user.click(within(failure).getByRole('button', { name: 'Try again' }));

    expect(await screen.findByText('42')).toBeInTheDocument();
    expect(screen.queryByText('The figures could not be loaded')).not.toBeInTheDocument();
  });

  it('hides_a_card_the_server_refuses_and_offers_a_retry_when_one_fails', async () => {
    server.use(
      failApi('/api/labs/class-slots', 403, 'Not yours'),
      failApi('/api/grading/assignments', 503, 'Grading is restarting. Try again in a minute.'),
    );
    renderStudio({ plugins, nav: facultyNav });

    const grading = await card('Work to grade');
    expect(await within(grading).findByText('Grading is restarting. Try again in a minute.')).toBeInTheDocument();
    expect(within(grading).getByRole('button', { name: 'Try again' })).toBeInTheDocument();
    await card('Labs to publish');
    expect(screen.queryByRole('region', { name: 'Next class' })).not.toBeInTheDocument();
  });

  it('offers_one_next_action_when_nothing_needs_the_person', async () => {
    renderStudio({ plugins, nav: r0StudentNav });

    expect(await screen.findByText('Nothing needs you right now')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open AI chat' })).toHaveAttribute('href', '/chat');
  });

  it('says_what_to_do_when_no_area_is_open_yet', async () => {
    renderStudio({ plugins, nav: { person: { display_name: 'New Person', roles: [] }, sections: [home] } });

    expect(await screen.findByText('No studio areas are open to you yet')).toBeInTheDocument();
    expect(screen.getByText(/give your account a role/)).toBeInTheDocument();
  });
});
