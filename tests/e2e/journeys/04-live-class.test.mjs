import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Api, account, mentor, needState, withPage } from '../lib.mjs';

const labTitle = 'Journey regression lab';
const statuses = /^(Not joined|On CPU|On GPU|Waiting|Stuck|Finished)$/;

test('mentor runs the live class: sees every student with a status, messages one, confirms attendance', async (t) => {
  const reservation = needState('liveReservation');
  const student = account(needState('liveStudent'));
  const body = `Journey: check cell 3 before your turn ends (${Date.now()})`;
  const api = await Api.signIn(mentor());
  const live = await api.get(`/api/planner/reservations/${reservation}/live`);
  assert.equal(live.running, true, 'the lab booked by the student journey is running');

  await withPage(mentor(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Live class' }).click();
    await page.getByRole('heading', { name: 'Live class', level: 1 }).waitFor();
    await page.locator(`a[href$="/planner/live/${reservation}"]`).first().click();
    await page.getByRole('heading', { name: live.title, level: 1 }).waitFor();
    await page.getByText(/Running now\. This page refreshes by itself\./).waitFor();

    const table = page.getByRole('table', { name: 'Students' });
    const rows = table.getByRole('row').filter({ has: page.getByRole('button', { name: /^Help / }) });
    await rows.first().waitFor();
    const showAll = page.getByRole('region', { name: 'Students' }).getByRole('button', { name: /^Show all / });
    if (await showAll.isVisible()) {
      await showAll.click();
    }
    assert.equal(await rows.count(), live.students.length, 'every student of the batch is listed');
    for (const text of await rows.allInnerTexts()) {
      const cells = text.split(/[\t\n]/).map((cell) => cell.trim());
      assert.ok(cells.some((cell) => statuses.test(cell)), `each student has a status: ${text}`);
    }
    const mine = rows.filter({ hasText: student.display_name });
    await mine.waitFor();

    await page.getByRole('button', { name: `Help ${student.display_name}` }).click();
    const panel = page.getByRole('dialog', { name: `Help ${student.display_name}` });
    await panel.getByLabel('Message').fill(body);
    await panel.getByRole('button', { name: 'Send message' }).click();
    await page.getByText(`Message sent to ${student.display_name}.`).waitFor();
  });

  await withPage(student, t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'My labs' }).click();
    await page.getByRole('link', { name: `Open notebook for ${labTitle}` }).click();
    await page.getByRole('heading', { name: labTitle, level: 1 }).waitFor();
    const messages = page.getByRole('region', { name: 'Messages from your mentor' });
    await messages.getByText(body).waitFor({ timeout: 45000 });
  });

  const marked = await api.get(`/api/planner/reservations/${reservation}/attendance`);
  const mark = marked.rows.find((row) => row.name === student.display_name);
  assert.ok(mark, 'the seat-journey student has an attendance row');
  assert.notEqual(mark.autoStatus, 'absent', 'joining the lab is marked automatically');
  assert.equal(mark.correctedBy, null, 'the mark is automatic');

  await withPage(mentor(), t, async (page) => {
    await page.goto(new URL(`/planner/live/${reservation}`, page.url()).toString());
    const sheet = page.getByRole('table', { name: 'Attendance' });
    await sheet.waitFor();
    await page.getByLabel('Find a student').fill(student.display_name);
    await sheet.getByRole('row').filter({ hasText: student.display_name }).getByText('Automatic').waitFor();
    const own = sheet.getByRole('row').filter({ hasText: student.display_name });
    await own.getByRole('button', { name: /^Confirm / }).click();
    await page.getByText('1 student confirmed.').waitFor();
    await own.getByText(/^Mentor confirmed: /).waitFor();
    await own.getByRole('button', { name: /^Return .* to automatic$/ }).click();
    await page.getByText('1 student back to automatic.').waitFor();
    await own.getByText('Automatic').waitFor();
    await page.getByRole('button', { name: 'Confirm attendance' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Confirm for the class' }).click();
    await page.getByText('Attendance confirmed.').waitFor();
    await page.getByText(/^Confirmed /).waitFor();
  });

  const attendance = await api.get(`/api/planner/reservations/${reservation}/attendance`);
  assert.ok(attendance.confirmedAt, 'attendance is stored as confirmed');
  assert.equal(attendance.rows.length, live.students.length, 'attendance lists every student of the batch');
});

test('mentor opens class analytics for their batches', async (t) => {
  await withPage(mentor(), t, async (page) => {
    await page.goto(new URL('/reports/analytics', page.url()).toString());
    await page.getByRole('heading', { name: 'Class analytics', level: 1 }).waitFor();
    await page.getByText('Students at risk').waitFor();
    await page.getByRole('tab', { name: /^Students \(/ }).click();
    await page.getByRole('button', { name: 'Download CSV' }).waitFor();
  });
  const api = await Api.signIn(mentor());
  const figures = await api.get('/api/insights/class-analytics');
  assert.ok(figures.totals.sessions >= 1, 'the live lab is counted');
});
