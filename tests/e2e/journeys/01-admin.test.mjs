import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import {
  Api,
  admin,
  daysAhead,
  findInWeeks,
  leaver,
  localInput,
  mentor,
  menuOf,
  rosterCsv,
  saveState,
  students,
  withPage,
} from '../lib.mjs';

const batchName = 'Journey Year 3 Batch A';
const holidayReason = 'Journey holiday: university closed';

test('admin signs in and sees the admin pages first, then every other page they may open, with Advanced below', async (t) => {
  await withPage(admin(), t, async (page) => {
    const menu = await menuOf(page);
    assert.deepEqual(menu.main, [
      'Overview',
      'Approvals',
      'GPU calendar',
      'People and batches',
      'AI models',
      'Reports',
      'Settings',
      'Audit log',
    ]);
    assert.deepEqual(menu.teaching, ['Build labs', 'Timetable and booking', 'Live class', 'Grading']);
    assert.deepEqual(menu.personal, ['My notebooks', 'Practice requests', 'AI chat', 'My account']);
    await page.getByRole('navigation', { name: 'Studio' }).getByText('Advanced', { exact: true }).waitFor();
    assert.ok(menu.advanced.length > 0, 'the Advanced group holds the rarely used admin pages');
    assert.ok(menu.advanced.includes('Role permissions'));
    assert.ok(menu.advanced.includes('Connections'));
  });
});

test('admin sets the planner up: GPU shares, roles and settings', async () => {
  const api = await Api.signIn(admin());
  const settings = await api.get('/api/planner/settings');
  const wanted = {
    ...settings,
    shareGb: 24,
    sharesPerLabGpu: 4,
    labGpus: 2,
    researchGpus: 1,
    aiAnswerGpus: 1,
    approvalThresholdPercent: 85,
    practiceMinutesPerWeek: 60,
  };
  await api.expect(200, 'PUT', '/api/planner/settings', wanted);
  const stored = await api.get('/api/planner/settings');
  assert.equal(stored.practiceMinutesPerWeek, 60);
  assert.equal(stored.labGpus * stored.sharesPerLabGpu, 8, 'two lab GPUs give eight shares');
  const rules = await api.get('/api/planner/approval-rules');
  const manual = rules.map((rule) => (rule.roleKey === 'student' ? { ...rule, mode: 'manual' } : rule));
  await api.expect(200, 'PUT', '/api/planner/approval-rules', manual);
  const after = await api.get('/api/planner/approval-rules');
  assert.equal(after.find((rule) => rule.roleKey === 'student').mode, 'manual');
  assert.equal(after.find((rule) => rule.roleKey === 'faculty').mode, 'automatic');
});

test('admin creates a batch, imports generated students and assigns a mentor with details', async (t) => {
  await withPage(admin(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'People and batches' }).click();
    await page.getByRole('link', { name: 'Batches', exact: true }).click();
    await page.getByRole('heading', { name: 'Batches', level: 1 }).waitFor();
    await page.getByRole('button', { name: /^(New batch|Create a batch)$/ }).first().click();
    const form = page.getByRole('form', { name: 'New batch' });
    await form.getByLabel('Name').fill(batchName);
    await form.getByLabel('Programme (optional)').fill('CSE AIML');
    await form.getByLabel('Year of study').selectOption({ label: 'Year 3' });
    await form.getByRole('button', { name: 'Create batch' }).click();
    await page.getByRole('heading', { name: batchName, level: 1 }).waitFor();
    const cohortId = page.url().split('/').pop();
    assert.match(cohortId, /^[0-9a-f-]{36}$/);

    await page.getByLabel('Class list (CSV)').setInputFiles(rosterCsv);
    const importButton = page.getByRole('button', { name: 'Import class list' });
    await importButton.waitFor();
    await assertEnabled(importButton);
    await importButton.click();
    await page.getByText(new RegExp(`${students().length}\\b.*(added|new|imported)`, 'i')).first().waitFor();

    const assign = page.getByRole('form', { name: `Assign faculty to ${batchName}` });
    await assign.getByLabel('Faculty member').selectOption({ label: mentor().display_name });
    await assign.getByRole('button', { name: 'Add to this batch' }).click();
    await page.getByRole('list', { name: `Teachers of ${batchName}` }).getByText(mentor().display_name).waitFor();

    await page.goto(`${page.url().split('/admin')[0]}/admin/users`);
    await page.getByRole('list', { name: 'People' }).getByRole('link', { name: mentor().display_name, exact: true }).click();
    const details = page.getByRole('form', { name: `Staff details of ${mentor().display_name}` });
    await details.getByLabel('Employee ID').fill('E2E-0001');
    await details.getByLabel('Department').fill('Computer Science');
    await details.getByLabel('Phone').fill('+91 80000 00001');
    await details.getByRole('button', { name: 'Save details' }).click();
    await page.getByText(`Saved the details of ${mentor().display_name}.`).waitFor();

    const api = await Api.signIn(admin());
    const cohort = await api.get(`/api/people/cohorts/${cohortId}`);
    assert.equal(cohort.enrolled ?? cohort.students?.length ?? cohort.enrolments?.length, students().length);
    const people = await api.get('/api/people/users');
    const mentorRow = (people.users ?? people).find((person) => person.display_name === mentor().display_name);
    const stored = await api.get(`/api/people/users/${mentorRow.id}/staff-details`);
    assert.deepEqual(
      { employee_id: stored.employee_id, department: stored.department, phone: stored.phone },
      { employee_id: 'E2E-0001', department: 'Computer Science', phone: '+91 80000 00001' },
    );
    saveState({ cohortId, batchName });
  });
});

test('admin blocks a holiday on the GPU calendar', async (t) => {
  const from = daysAhead(9, 0);
  const until = daysAhead(9, 23, 30);
  await withPage(admin(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'GPU calendar' }).click();
    await page.getByRole('heading', { name: 'GPU calendar', level: 1 }).waitFor();
    await page.getByRole('button', { name: 'Block time' }).click();
    await page.getByLabel('Block from').fill(localInput(from));
    await page.getByLabel('Block until').fill(localInput(until));
    await page.getByLabel('Reason').fill(holidayReason);
    await page.getByRole('button', { name: 'Block this time' }).click();
    const row = await findInWeeks(page, page.getByRole('listitem').filter({ hasText: holidayReason }));
    assert.match(await row.innerText(), /Blocked[\s\S]*Confirmed/);
  });
  const api = await Api.signIn(admin());
  const calendar = await api.get(
    `/api/planner/calendar?from=${encodeURIComponent(from.toISOString())}&to=${encodeURIComponent(until.toISOString())}`,
  );
  const block = calendar.find((item) => item.kind === 'block');
  assert.ok(block, 'the holiday is on the calendar');
  assert.equal(block.state, 'confirmed');
  saveState({ holiday: { from: from.toISOString(), until: until.toISOString() } });
});

test('admin approves a manual practice request on the GPU calendar', async (t) => {
  const requester = students().at(-1);
  const student = await Api.signIn(requester);
  const startsAt = daysAhead(2, 17);
  const made = await student.expect(200, 'POST', '/api/planner/requests', {
    kind: 'practice',
    startsAt: startsAt.toISOString(),
    minutes: 30,
    reason: 'Journey practice before the lab',
  });
  assert.equal(made.state, 'requested', 'student requests wait for an admin when the student rule is manual');
  await withPage(admin(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'GPU calendar' }).click();
    await page.getByRole('heading', { name: 'GPU calendar', level: 1 }).waitFor();
    const row = await findInWeeks(page, page.getByRole('list', { name: 'Waiting for approval' }).getByRole('listitem').filter({ hasText: made.title }));
    assert.match(await row.innerText(), /Practice/);
    await row.getByRole('button', { name: `Approve ${made.title}` }).click();
    await page.getByRole('list', { name: 'Waiting for approval' }).waitFor({ state: 'detached' });
  });
  const after = await student.get(
    `/api/planner/calendar?from=${encodeURIComponent(startsAt.toISOString())}&to=${encodeURIComponent(new Date(startsAt.getTime() + 3600000).toISOString())}`,
  );
  assert.equal(after.find((item) => item.id === made.id)?.state, 'confirmed');
  saveState({ approvedPractice: made.id });
});

test('admin downloads the weekly report as Excel and PDF', async (t) => {
  await withPage(admin(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Reports' }).click();
    await page.getByRole('heading', { name: 'Weekly report', level: 1 }).waitFor();
    for (const [link, magic, extension] of [
      ['Download Excel', 'PK', '.xlsx'],
      ['Download PDF', '%PDF', '.pdf'],
    ]) {
      const [download] = await Promise.all([page.waitForEvent('download'), page.getByRole('link', { name: link }).click()]);
      assert.ok(download.suggestedFilename().endsWith(extension), `${link} gave ${download.suggestedFilename()}`);
      const bytes = readFileSync(await download.path());
      assert.equal(bytes.subarray(0, magic.length).toString('latin1'), magic);
      assert.ok(bytes.length > 500, `${link} is not empty`);
    }
  });
});

test('admin disables an account: access ends at once and the work stays', async (t) => {
  const person = leaver();
  const session = await Api.signIn(person);
  const work = await session.expect(200, 'POST', '/api/planner/requests', {
    kind: 'practice',
    startsAt: daysAhead(3, 16).toISOString(),
    minutes: 20,
    reason: 'Journey work that must outlive the account',
  });
  await withPage(admin(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'People and batches' }).click();
    await page.getByRole('heading', { name: 'People', level: 1 }).waitFor();
    await page.getByRole('list', { name: 'People' }).getByRole('link', { name: person.display_name, exact: true }).click();
    await page.getByRole('button', { name: `Disable ${person.display_name}` }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Disable', exact: true }).click();
    await page.getByRole('button', { name: `Enable ${person.display_name}` }).waitFor();
  });
  const refused = await session.call('GET', '/api/auth/me');
  assert.equal(refused.status, 401, 'the open session ends at once');
  const again = await fetch(`${new URL('/api/auth/local/sign-in', process.env.E2E_HOST ?? 'http://127.0.0.1:8787')}`, {
    method: 'POST',
    headers: { 'content-type': 'application/json', origin: process.env.E2E_HOST ?? 'http://127.0.0.1:8787' },
    body: JSON.stringify({ username: person.username, password: person.password }),
  });
  assert.notEqual(again.status, 204, 'a disabled account cannot sign in again');
  const api = await Api.signIn(admin());
  const kept = await api.get(
    `/api/planner/calendar?from=${encodeURIComponent(daysAhead(3, 0).toISOString())}&to=${encodeURIComponent(daysAhead(4, 0).toISOString())}`,
  );
  assert.ok(
    kept.some((item) => item.id === work.id),
    'the disabled person’s reservation is still stored',
  );
  saveState({ leaverWork: work.id });
});

test('admin sees who did what and why in the audit log', async (t) => {
  const api = await Api.signIn(admin());
  const log = await api.get('/api/admin/audit?limit=200');
  const entries = log.entries;
  const expected = [
    { what: 'the holiday block', match: (entry) => entry.method === 'POST' && entry.path === '/api/planner/blocks' },
    { what: 'the new batch', match: (entry) => entry.method === 'POST' && entry.path === '/api/people/cohorts' },
    { what: 'the disabled account', match: (entry) => entry.path.endsWith('/disabled') },
  ].map(({ what, match }) => {
    const entry = entries.find((item) => match(item) && item.status !== null && item.status < 400);
    assert.ok(entry, `${what} is audited: ${JSON.stringify(entries.map((item) => `${item.method} ${item.path}`))}`);
    assert.equal(entry.actor?.display_name, admin().display_name, `${what} is audited as the admin`);
    return { what, entry };
  });
  await withPage(admin(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Audit log' }).click();
    await page.getByRole('heading', { name: 'Audit log', level: 1 }).waitFor();
    for (const { what, entry } of expected) {
      const filter = page.getByRole('form', { name: 'Filter the audit log' });
      await filter.getByLabel('Who', { exact: true }).selectOption({ label: admin().display_name });
      const action = filter.getByLabel('Action', { exact: true });
      if (!(await action.isVisible())) {
        await filter.locator('summary').click();
      }
      await action.fill(`${entry.method} ${entry.path}`);
      await filter.getByRole('button', { name: 'Apply filters' }).click();
      const timeline = page.getByRole('region', { name: 'Audit log entries' });
      const row = timeline.getByRole('listitem').filter({ hasText: entry.request_id });
      const older = page.getByRole('button', { name: 'Show older entries' });
      let shown = false;
      for (let pageNumber = 0; !shown && pageNumber < 10; pageNumber += 1) {
        shown = await row
          .waitFor({ state: 'attached', timeout: 5000 })
          .then(() => true)
          .catch(() => false);
        if (!shown && (await older.isVisible())) {
          await older.click();
        }
      }
      assert.ok(shown, `the audit log lists the entry of ${what} (request ${entry.request_id})`);
      await row.getByText(admin().display_name, { exact: true }).waitFor();
      await row.locator('summary').filter({ hasText: entry.summary }).click();
      await row.getByText(`${entry.method} ${entry.path}`, { exact: true }).waitFor();
      await row.getByText(entry.request_id, { exact: true }).waitFor();
    }
  });
  const reasoned = await api.get('/api/planner/calendar?from=' + encodeURIComponent(daysAhead(8, 0).toISOString()) + '&to=' + encodeURIComponent(daysAhead(11, 0).toISOString()));
  assert.ok(JSON.stringify(reasoned).includes(holidayReason), 'the reason for the block is kept');
});

async function assertEnabled(locator) {
  for (let attempt = 0; attempt < 50; attempt += 1) {
    if (await locator.isEnabled()) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 200));
  }
  assert.fail('the button stayed disabled');
}
