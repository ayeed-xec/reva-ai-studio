import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import {
  Api,
  daysAhead,
  localInput,
  mentor,
  menuOf,
  needState,
  saveState,
  students,
  withPage,
} from '../lib.mjs';

const fixtures = join(fileURLToPath(new URL('.', import.meta.url)), '..', 'fixtures');
const labTitle = 'Journey regression lab';
const experiments = [
  { title: 'Clean the data', device: 'cpu', minutes: '30', help: 'full', marks: '10' },
  { title: 'Plot the features', device: 'cpu', minutes: '30', help: 'hints', marks: '10' },
  { title: 'Train on the GPU', device: 'gpu', minutes: '20', help: 'off', marks: '20' },
];

test('mentor signs in and sees the teaching pages first, then every other page they may open', async (t) => {
  await withPage(mentor(), t, async (page) => {
    const menu = await menuOf(page);
    assert.deepEqual(menu.main, [
      'Home',
      'My batches',
      'Build labs',
      'Timetable and booking',
      'Live class',
      'Grading',
      'Reports',
    ]);
    assert.deepEqual(menu.personal, ['My notebooks', 'AI chat', 'AI models', 'My account']);
    assert.deepEqual(menu.advanced, []);
  });
});

test('mentor builds a lab with two CPU and one GPU experiment, trials it and publishes it', async (t) => {
  const cohortId = needState('cohortId');
  const batchName = needState('batchName');
  await withPage(mentor(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Build labs' }).click();
    await page.getByRole('heading', { name: 'Build labs', level: 1 }).waitFor();
    await page.getByRole('button', { name: 'Create a lab' }).click();
    const form = page.getByRole('form', { name: 'New lab' });
    await form.getByLabel('Lab code').fill('J21');
    await form.getByLabel('Title').fill(labTitle);
    await form.getByLabel('Learning objective').fill('Clean, plot and train a small regression model.');
    await form.getByRole('button', { name: 'Create lab and continue' }).click();
    await page.getByRole('heading', { name: labTitle, level: 1 }).waitFor();
    const labId = page.url().split('/').pop();

    await page.getByLabel('Add files').setInputFiles([join(fixtures, 'notebook.ipynb'), join(fixtures, 'checks.py')]);
    const files = page.getByRole('list', { name: 'Lab files of version 1' });
    await files.getByRole('link', { name: 'notebook.ipynb', exact: true }).waitFor();
    await files.getByRole('link', { name: 'checks.py', exact: true }).waitFor();

    for (const experiment of experiments) {
      await page.getByRole('button', { name: 'New experiment' }).click();
      const editor = page.getByRole('form', { name: 'New experiment' });
      await editor.getByLabel('Title').fill(experiment.title);
      await editor.getByLabel('Required function and result names').fill('clean');
      await editor.getByLabel('Aim').fill(`Aim of ${experiment.title}`);
      await editor.getByLabel('Instructions or pseudocode').fill('1. Load the rows\n2. Drop the missing ones');
      await editor.getByLabel('Runs on').selectOption(experiment.device);
      await editor.getByLabel('Minutes').fill(experiment.minutes);
      await editor.getByLabel('Marks').fill(experiment.marks);
      await editor.getByLabel('AI help').selectOption(experiment.help);
      await editor.getByRole('button').first().click();
      await editor.waitFor({ state: 'detached' });
      await page.getByRole('table', { name: 'Experiments' }).getByRole('cell', { name: new RegExp(`^\\d+\\. ${experiment.title}`) }).waitFor();
    }
    for (const experiment of experiments) {
      await page.getByLabel(`Solution for ${experiment.title}`).setInputFiles(join(fixtures, 'solution.py'));
      await page.getByLabel(`Checks for ${experiment.title}`).setInputFiles(join(fixtures, 'experiment-checks.py'));
    }
    const api = await Api.signIn(mentor());
    await waitUntil(async () => {
      const list = await api.get(`/api/labs/labs/${labId}/versions/1/experiments`);
      const all = list.experiments ?? list;
      return all.length === 3 && all.every((item) => item.has_solution && item.has_checks);
    }, 'every experiment has its private solution and checks');

    const steps = page.getByRole('navigation', { name: 'Lab steps' });
    await steps.getByRole('button', { name: /^Test/ }).click();
    await page.getByRole('button', { name: 'Try this lab' }).click();
    await page.getByText(/The solution scored \d+ of \d+ marks\./).waitFor({ timeout: 120000 });
    await steps.getByRole('button', { name: /^Content/ }).click();
    await page.getByRole('region', { name: 'Before booking' }).getByText('Trial passed').waitFor({ timeout: 30000 });

    await steps.getByRole('button', { name: /^Publish/ }).click();
    const publish = page.getByRole('form', { name: 'Publish' });
    await publish.getByLabel('Batch').selectOption({ label: batchName });
    await publish.getByLabel('Opens').fill(localInput(new Date(Date.now() - 3600000)));
    await publish.getByLabel('Due').fill(localInput(daysAhead(20, 17)));
    await publish.getByRole('button', { name: `Publish to ${batchName}` }).click();
    await page.getByRole('region', { name: 'Published to' }).getByText(batchName).waitFor();

    const student = await Api.signIn(students()[0]);
    const assigned = await student.get('/api/labs/assigned');
    const mine = assigned.labs.find((item) => item.title === labTitle);
    assert.ok(mine, 'a student of the batch sees the published lab');
    const list = (await api.get(`/api/labs/labs/${labId}/versions/1/experiments`)).experiments;
    assert.deepEqual(
      list.map((item) => [item.title, item.device, item.ai_help]),
      experiments.map((item) => [item.title, item.device, item.help]),
    );
    const leak = await student.call('GET', `/api/labs/labs/${labId}/versions/1/experiments/${list[0].id}/solution`);
    assert.notEqual(leak.status, 200, 'students never read the private solution');
    saveState({
      labId,
      labVersion: 1,
      assignmentId: mine.assignment_id,
      experimentIds: Object.fromEntries(list.map((item) => [item.title, item.id])),
    });
  });
});

const bookingStart = daysAhead(6, 9, 30);

test('mentor previews the booking for the batch: groups, turns and GPU minutes per student, then confirms', async (t) => {
  const batchName = needState('batchName');
  await withPage(mentor(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Timetable and booking' }).click();
    await page.getByRole('heading', { name: 'Timetable and booking', level: 1 }).waitFor();
    const booking = page.getByRole('form', { name: 'Book a lab' });
    await booking.getByLabel('Batch', { exact: true }).selectOption({ label: batchName });
    await booking.getByLabel('Lab', { exact: true }).selectOption({ label: labTitle });
    await booking.getByLabel('Starts at', { exact: true }).fill(localInput(bookingStart));
    await booking.getByLabel('Minutes', { exact: true }).fill('180');
    await booking.getByLabel('Repeat weeks', { exact: true }).fill('0');
    await booking.getByRole('button', { name: 'Preview' }).click();
    const preview = page.getByRole('form', { name: 'Book a lab' });
    await preview.getByRole('heading', { name: 'Ready to book' }).waitFor();
    const facts = await definitions(preview);
    t.diagnostic(`preview: ${JSON.stringify(facts)}`);
    assert.equal(facts['GPU seats'], '32', 'eight 24 GB shares at four students a share give 32 seats');
    const seats = Number.parseInt(facts['GPU seats'], 10);
    const groups = String(Math.ceil(students().length / seats));
    assert.equal(facts['Groups'], groups, `${students().length} students in groups of at most ${seats}`);
    assert.match(facts['Turn length'], /\d+ min/);
    assert.match(facts['GPU minutes per student'], /^\d+/);
    assert.ok(Number.parseInt(facts['GPU minutes per student'], 10) >= 20, 'each student gets the GPU experiment minutes');
    await page.getByRole('button', { name: 'Confirm booking' }).click();
    const booked = page.getByRole('form', { name: 'Book a lab' });
    await booked.getByRole('heading', { name: 'Booked', exact: true }).waitFor();
    await page.getByRole('list', { name: 'Sessions' }).getByText('Confirmed').waitFor();
  });
  const api = await Api.signIn(mentor());
  const calendar = await api.get(window(bookingStart, 4));
  const lab = calendar.find((item) => item.kind === 'lab' && item.state === 'confirmed');
  assert.ok(lab, 'the lab is confirmed on the calendar');
  const turns = await api.get(`/api/planner/reservations/${lab.id}/turns`);
  const list = turns.turns ?? turns;
  const people = new Set(list.map((turn) => turn.userId ?? turn.user_id ?? turn.student_id));
  assert.equal(people.size, students().length, 'every student of the batch has a GPU turn');
  saveState({ labReservation: lab.id, bookingStart: bookingStart.toISOString() });
});

test('mentor books a semester timetable that repeats every week', async () => {
  const api = await Api.signIn(mentor());
  const request = {
    cohortId: needState('cohortId'),
    assignmentId: null,
    labId: needState('labId'),
    labVersion: 1,
    startsAt: daysAhead(1, 14).toISOString(),
    minutes: 120,
    repeatWeeks: 2,
  };
  const preview = await api.expect(200, 'POST', '/api/planner/preview', request);
  assert.equal(preview.reservations.length, 2, 'one session this week and one the next');
  const booked = await api.expect(200, 'POST', '/api/planner/labs', request);
  assert.equal(booked.decision.outcome, 'approved');
  assert.ok(booked.reservations.every((item) => item.state === 'confirmed'));
  const series = new Set(booked.reservations.map((item) => item.seriesId));
  assert.equal(series.size, 1, 'the weekly sessions belong to one series');
  assert.equal(
    new Date(booked.reservations[1].startsAt) - new Date(booked.reservations[0].startsAt),
    7 * 24 * 3600 * 1000,
  );
  saveState({ series: booked.reservations.map((item) => item.id) });
});

test('mentor cancels a session and its seats are free again', async (t) => {
  const api = await Api.signIn(mentor());
  const [first] = needState('series');
  const request = {
    cohortId: needState('cohortId'),
    assignmentId: null,
    labId: needState('labId'),
    labVersion: 1,
    startsAt: daysAhead(1, 14).toISOString(),
    minutes: 120,
    repeatWeeks: 0,
  };
  const crowded = await api.expect(200, 'POST', '/api/planner/preview', request);
  t.diagnostic(`while booked: ${JSON.stringify(crowded.decision)}`);
  assert.notEqual(crowded.decision.outcome, 'approved', 'a second class cannot take seats the first one holds');
  await api.expect(200, 'POST', `/api/planner/reservations/${first}/cancel`, { reason: 'Journey: class moved' });
  const start = new Date(request.startsAt);
  const calendar = await api.get(
    `/api/planner/calendar?from=${encodeURIComponent(start.toISOString())}&to=${encodeURIComponent(new Date(start.getTime() + 7200000).toISOString())}`,
  );
  assert.equal(calendar.find((item) => item.id === first)?.state, 'cancelled');
  const again = await api.expect(200, 'POST', '/api/planner/labs', request);
  assert.equal(again.reservations[0].state, 'confirmed', 'the freed seats take a new booking at the same time');
});

test('mentor reviews the automatic marks and releases the grades', async (t) => {
  const assignmentId = needState('assignmentId');
  const student = await Api.signIn(students()[0]);
  const notebook = JSON.parse(readFileSync(join(fixtures, 'notebook.ipynb'), 'utf8'));
  notebook.cells[1].source = ['answer = 42'];
  await student.expect(202, 'POST', `/api/grading/my/assignments/${assignmentId}/submissions`, notebook);
  const api = await Api.signIn(mentor());
  await waitUntil(async () => {
    const answer = await api.get(`/api/grading/assignments/${assignmentId}/submissions`);
    const list = answer.submissions ?? answer;
    return list.length > 0 && list.every((item) => !['queued', 'running'].includes(item.state ?? item.status));
  }, 'the fake grader marked the submission');
  const graded = await api.get(`/api/grading/assignments/${assignmentId}/submissions`);
  const submission = (graded.submissions ?? graded)[0];
  await api.expect(200, 'POST', `/api/grading/submissions/${submission.id ?? submission.submission_id}/override`, {
    points: 2,
    reason: 'Journey: the answer was checked by hand',
  });
  await withPage(mentor(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Grading' }).click();
    await page.getByRole('link', { name: new RegExp(labTitle) }).first().click();
    await page.getByRole('button', { name: 'Release grades' }).click();
    await page.getByRole('dialog').getByRole('button', { name: 'Release grades now' }).click();
    await page.getByText(/^Released /).first().waitFor();
  });
});

async function definitions(region) {
  const terms = await region.locator('dt').allInnerTexts();
  const values = await region.locator('dd').allInnerTexts();
  return Object.fromEntries(terms.map((term, index) => [term.trim(), values[index]?.trim()]));
}

function window(start, hours) {
  const to = new Date(start.getTime() + hours * 3600000);
  return `/api/planner/calendar?from=${encodeURIComponent(start.toISOString())}&to=${encodeURIComponent(to.toISOString())}`;
}

async function waitUntil(check, what, seconds = 20) {
  for (let attempt = 0; attempt < seconds * 4; attempt += 1) {
    if (await check()) {
      return;
    }
    await new Promise((resolve) => setTimeout(resolve, 250));
  }
  assert.fail(`timed out waiting until ${what}`);
}

