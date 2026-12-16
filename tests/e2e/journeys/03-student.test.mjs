import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Api, daysAhead, localInput, loner, mentor, menuOf, needState, routePresent, students, withPage } from '../lib.mjs';

const labTitle = 'Journey regression lab';
const student = () => students()[0];

test('student signs in and sees the seven-entry menu', async (t) => {
  await withPage(student(), t, async (page) => {
    const menu = await menuOf(page);
    assert.deepEqual(menu.main, [
      'Home',
      'My labs',
      'My notebooks',
      'My grades',
      'Practice requests',
      'AI chat',
      'My account',
    ]);
    assert.deepEqual(menu.advanced, []);
  });
});

test('student Home and My labs show the lab of their batch', async (t) => {
  await withPage(student(), t, async (page) => {
    const labs = page.getByRole('region', { name: 'My labs' });
    await labs.waitFor();
    assert.doesNotMatch(await labs.innerText(), /None yet/);
    await labs.getByRole('link', { name: 'Open my labs' }).click();
    await page.getByText(labTitle).first().waitFor();
  });
});

test('student Home shows the next GPU turn', async (t) => {
  await withPage(student(), t, async (page) => {
    await page.getByRole('region', { name: 'My labs' }).waitFor();
    const turn = page.getByRole('region', { name: /turn/i }).first();
    const shown = await turn
      .waitFor({ timeout: 3000 })
      .then(() => true)
      .catch(() => false);
    if (!shown) {
      t.skip('Home has no next-turn card on this base; the turn shows in the lab notebook (tested below) until package G adds it to Home');
      return;
    }
    assert.match(await turn.innerText(), /GPU/);
  });
});

test('student asks for practice time within the weekly quota and is refused over it', async (t) => {
  const first = daysAhead(2, 18);
  const second = daysAhead(2, 19, 30);
  await withPage(student(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Practice requests' }).click();
    await page.getByRole('heading', { name: 'Practice requests', level: 1 }).waitFor();
    await page.getByLabel('What for').selectOption('practice');
    await page.getByLabel('Starts at').fill(localInput(first));
    await page.getByLabel('Minutes').fill('45');
    await page.getByLabel('Reason').fill('Journey: finish the GPU experiment');
    await page.getByRole('button', { name: 'Request GPU time' }).click();
    const mine = page.getByRole('list', { name: 'My requests' });
    await mine.getByText(/Practice on .*: (Waiting for approval|Confirmed)/).waitFor();

    await page.getByLabel('Starts at').fill(localInput(second));
    await page.getByLabel('Minutes').fill('30');
    await page.getByRole('button', { name: 'Request GPU time' }).click();
    const refusal = page.getByRole('alert');
    await refusal.waitFor();
    assert.match(await refusal.innerText(), /practice|week|limit|minutes/i);
    assert.equal(await mine.getByRole('listitem').count(), 1, 'the refused request is not stored');
  });
  const api = await Api.signIn(student());
  const answer = await api.call('POST', '/api/planner/requests', {
    kind: 'practice',
    startsAt: second.toISOString(),
    minutes: 30,
    reason: 'over the quota',
  });
  assert.equal(answer.status, 409);
  assert.equal(answer.body.code, 'practice_limit');
});

test('a student in no batch sees that on Home and asks to be added', async (t) => {
  const api = await Api.signIn(loner());
  if (!(await routePresent(api, 'GET', '/api/people/me/batch'))) {
    t.skip('needs GET /api/people/me/batch, which package E (notebooks) adds; not on this base');
    return;
  }
  const before = await api.get('/api/people/me/batch');
  assert.equal(before.in_batch, false);
  await withPage(loner(), t, async (page) => {
    const notice = page.getByRole('region', { name: 'Not in a batch' });
    await notice.getByText('You are not in a batch yet').waitFor();
    await notice.getByLabel('Message to the AI Lab administrators').fill('Please add me to Journey Year 3 Batch A.');
    await notice.getByRole('button', { name: 'Ask to be added' }).click();
    await page.getByText('You asked to be added to your batch.').waitFor();
  });
  const after = await api.get('/api/people/me/batch');
  assert.ok(after.request, 'the request to be added is stored');
});

test('notebook AI follows the help level of each experiment', async () => {
  const api = await Api.signIn(student());
  const ids = needState('experimentIds');
  await api.get(`/api/notebooks/labs/${needState('labId')}`);
  const full = await api.get(`/api/chat/notebook-ai/help?experiment=${ids['Clean the data']}`);
  assert.equal(full.help, 'full');
  assert.ok(full.actions.includes('write_code'));
  const hints = await api.get(`/api/chat/notebook-ai/help?experiment=${ids['Plot the features']}`);
  assert.equal(hints.help, 'hints');
  assert.ok(!hints.actions.includes('write_code'), 'hints and explanations only');
  const off = await api.get(`/api/chat/notebook-ai/help?experiment=${ids['Train on the GPU']}`);
  assert.equal(off.help, 'off');
  assert.deepEqual(off.actions, []);

  const refusedOff = await api.call('POST', '/api/chat/notebook-ai/ask', {
    action: 'explain',
    experiment_id: ids['Train on the GPU'],
    code: 'answer = None',
    error: null,
  });
  assert.equal(refusedOff.status, 403, `AI help is off for this experiment: ${JSON.stringify(refusedOff.body)}`);
  const refusedCode = await api.call('POST', '/api/chat/notebook-ai/ask', {
    action: 'write_code',
    experiment_id: ids['Plot the features'],
    code: 'answer = None',
    error: null,
  });
  assert.equal(refusedCode.status, 403, 'writing code is refused when help is hints only');
  const allowed = await api.call('POST', '/api/chat/notebook-ai/ask', {
    action: 'hint',
    experiment_id: ids['Clean the data'],
    code: 'answer = None',
    error: null,
  });
  assert.equal(allowed.status, 200, `a hint is given when help is full: ${JSON.stringify(allowed.body)}`);
});

test('student sees the released marks under My grades', async (t) => {
  await withPage(student(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'My grades' }).click();
    await page.getByRole('heading', { name: 'My grades', level: 1 }).waitFor();
    const row = page.getByRole('row').filter({ hasText: labTitle });
    await row.waitFor();
    assert.match(await row.innerText(), /2 \/ 2/);
  });
});

test('lab notebook: instructions, notebook and AI side by side, with the next GPU turn', async (t) => {
  const api = await Api.signIn(student());
  const lab = needState('labId');
  if (!(await routePresent(api, 'POST', `/api/notebooks/labs/${lab}/seat`))) {
    t.skip('needs the GPU seat routes of package E (POST /api/notebooks/labs/{lab}/seat); not on this base');
    return;
  }
  await withPage(student(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'My labs' }).click();
    await page.getByRole('link', { name: `Open notebook for ${labTitle}` }).click();
    await page.getByRole('heading', { name: labTitle, level: 1 }).waitFor();
    const instructions = page.getByRole('complementary', { name: 'Instructions' });
    const helper = page.getByRole('complementary', { name: 'AI helper' });
    await instructions.waitFor();
    await helper.waitFor();
    const sections = instructions.getByRole('region', { name: 'Experiments' });
    for (const title of ['Clean the data', 'Plot the features', 'Train on the GPU']) {
      await sections.getByRole('button', { name: new RegExp(title) }).waitFor();
    }
    await page.locator('main iframe').first().waitFor();
    const left = await instructions.boundingBox();
    const right = await helper.boundingBox();
    const frame = await page.locator('main iframe').first().boundingBox();
    assert.ok(left.x < frame.x && frame.x < right.x, 'instructions left, notebook middle, AI right');
    const seat = page.getByRole('region', { name: 'GPU seat' });
    await seat.getByRole('status').first().waitFor();
    assert.match(await seat.innerText(), /GPU turn (is at|starts at)|on the GPU|spare GPU seat|no GPU turn left/);
  });
});

test('lab notebook: the seat tells the student about the GPU turn ahead', async (t) => {
  const api = await Api.signIn(student());
  const lab = needState('labId');
  if (!(await routePresent(api, 'POST', `/api/notebooks/labs/${lab}/seat`))) {
    t.skip('needs the GPU seat routes of package E (POST /api/notebooks/labs/{lab}/seat); not on this base');
    return;
  }
  const seat = await api.expect(200, 'POST', `/api/notebooks/labs/${lab}/seat`);
  assert.ok(['planned', 'notified', 'active', 'waiting', 'none'].includes(seat.phase));
  assert.equal(seat.notice_minutes, 5);
  if (seat.phase === 'planned') {
    assert.ok(seat.starts_at, 'a planned turn says when it starts');
  }
});

test('lab notebook: notice five minutes before the GPU turn, then the student gives the seat back', async (t) => {
  const probe = await Api.signIn(student());
  const lab = needState('labId');
  if (!(await routePresent(probe, 'POST', `/api/notebooks/labs/${lab}/seat/give-back`))) {
    t.skip('needs the GPU seat routes of package E (POST /api/notebooks/labs/{lab}/seat/give-back); not on this base');
    return;
  }
  const teacher = await Api.signIn(mentor());
  const startsAt = new Date(Math.ceil((Date.now() + 90000) / 60000) * 60000);
  const booked = await teacher.expect(200, 'POST', '/api/planner/labs', {
    cohortId: needState('cohortId'),
    assignmentId: null,
    labId: lab,
    labVersion: 1,
    startsAt: startsAt.toISOString(),
    minutes: 60,
    repeatWeeks: 0,
  });
  assert.equal(booked.reservations[0].state, 'confirmed');
  let first = null;
  for (const person of students()) {
    const api = await Api.signIn(person);
    const seat = await api.expect(200, 'POST', `/api/notebooks/labs/${lab}/seat`);
    if (seat.phase === 'notified' && new Date(seat.starts_at).getTime() === startsAt.getTime()) {
      first = { person, api };
      break;
    }
  }
  assert.ok(first, 'a student of the first group is told about the turn that starts within five minutes');
  await withPage(first.person, t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'My labs' }).click();
    await page.getByRole('link', { name: `Open notebook for ${labTitle}` }).click();
    const seat = page.getByRole('region', { name: 'GPU seat' });
    await seat.getByText(/Your GPU turn starts at .*, in 5 minutes or less/).waitFor();
    const giveBack = seat.getByRole('button', { name: 'Give my seat back' });
    await giveBack.waitFor({ timeout: 240000 });
    await giveBack.click();
    await seat.getByText(/no GPU turn left|waiting for a spare GPU seat|runs on CPU/).waitFor({ timeout: 30000 });
  });
  const after = await first.api.expect(200, 'POST', `/api/notebooks/labs/${lab}/seat`);
  assert.notEqual(after.phase, 'active', 'after giving the seat back the notebook is not on the GPU');
});
