import { test } from 'node:test';
import assert from 'node:assert/strict';
import { Api, daysAhead, host, localInput, loner, mentor, menuOf, needState, saveState, students, withPage } from '../lib.mjs';

const labTitle = 'Journey regression lab';
const student = () => students()[0];

test('student signs in and sees the learning pages first, then every other page they may open', async (t) => {
  await withPage(student(), t, async (page) => {
    const menu = await menuOf(page);
    assert.deepEqual(menu.main, [
      'Home',
      'My labs',
      'My notebooks',
      'My grades',
      'Practice requests',
      'AI chat',
      'AI models',
      'My account',
    ]);
    assert.deepEqual(menu.personal, []);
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
  const teacher = await Api.signIn(mentor());
  const turns = await teacher.get(`/api/planner/reservations/${needState('labReservation')}/turns`);
  const seated = new Set(turns.filter((turn) => turn.userId !== null).map((turn) => turn.userId));
  let chosen = null;
  for (const person of students()) {
    const api = await Api.signIn(person);
    const mine = await api.expect(200, 'GET', '/api/planner/me/next-turn');
    if (mine.turn !== null && seated.size > 0) {
      chosen = { person, next: mine.turn };
      break;
    }
  }
  assert.ok(chosen, 'a generated student with a booked lab has a next GPU turn');
  const { person, next } = chosen;
  assert.ok(['planned', 'notified', 'active', 'missed'].includes(next.state));
  assert.equal(next.noticeMinutes, 5);
  assert.ok(new Date(next.endsAt).getTime() > Date.now());
  await withPage(person, t, async (page) => {
    const card = page.getByRole('region', { name: 'Your next GPU turn' });
    await card.waitFor();
    await card.getByText(next.labTitle, { exact: true }).waitFor();
    assert.match(await card.innerText(), /Coming up|Starting soon|On GPU now|Missed/);
    if (next.labId !== null) {
      assert.equal(await card.getByRole('link', { name: 'Open my lab' }).getAttribute('href'), `/notebooks/${next.labId}`);
    }
  });
});

test('student asks for practice time within the weekly quota and is refused over it', async (t) => {
  const first = daysAhead(2, 18);
  const second = daysAhead(2, 19, 30);
  await withPage(student(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'Practice requests' }).click();
    await page.getByRole('heading', { name: 'Practice requests', level: 1 }).waitFor();
    const form = page.getByRole('form', { name: 'Ask for GPU time' });
    await form.getByRole('group', { name: 'What is it for?' }).getByText('Practice', { exact: true }).click();
    await form.getByLabel('Starts at').fill(localInput(first));
    await form.getByRole('group', { name: 'How long?' }).getByText('45 min', { exact: true }).click();
    await form.getByLabel('Reason').fill('Journey: finish the GPU experiment');
    await form.getByRole('button', { name: 'Request GPU time' }).click();
    const mine = page.getByRole('list', { name: 'My requests' });
    await mine.getByRole('listitem').filter({ hasText: 'Practice' }).filter({ hasText: /Waiting for approval|Confirmed/ }).waitFor();

    await form.getByLabel('Starts at').fill(localInput(second));
    await form.getByRole('group', { name: 'How long?' }).getByText('30 min', { exact: true }).click();
    await form.getByLabel('Reason').fill('Journey: one more try');
    await form.getByRole('button', { name: 'Request GPU time' }).click();
    const refusal = form.getByRole('alert');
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

test('student creates an access key, lists the models with it from outside the studio, and revokes it', async (t) => {
  const keyName = 'Journey laptop';
  const models = `${host}/api/gateway/v1/models`;
  const withKey = (secret) => fetch(models, { headers: { authorization: `Bearer ${secret}` } });
  assert.equal((await fetch(models)).status, 401, 'the gateway answers nobody without a key or a session');
  await withPage(student(), t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'My account' }).click();
    await page.getByRole('navigation', { name: 'My account pages' }).getByRole('link', { name: 'Access keys' }).click();
    await page.getByRole('heading', { name: 'Access keys', level: 1 }).waitFor();
    await page.getByRole('button', { name: 'Create an access key' }).first().click();
    const form = page.getByRole('form', { name: 'Create an access key' });
    await form.getByLabel('Name').fill(keyName);
    await form.getByRole('button', { name: 'Create access key' }).click();

    const ready = page.getByRole('region', { name: `Your access key "${keyName}" is ready` });
    await ready.waitFor();
    const secret = (await ready.locator('pre').first().innerText()).trim();
    assert.match(secret, /^studio-key-[A-Za-z0-9_-]{20,}$/);

    const listed = await withKey(secret);
    assert.equal(listed.status, 200, `the new key lists the models: ${await listed.clone().text()}`);
    const served = await listed.json();
    assert.equal(served.object, 'list');
    assert.ok(Array.isArray(served.data));

    const setup = page.getByRole('region', { name: 'Set up your coding tools' });
    const config = JSON.parse(await setup.locator('pre').filter({ hasText: '@ai-sdk/openai-compatible' }).innerText());
    assert.equal(config.provider.reva.options.baseURL, `${host}/api/gateway/v1`);
    assert.equal(config.provider.reva.options.apiKey, '{env:REVA_API_KEY}');
    for (const model of served.data.filter((item) => item.kind !== 'embedding')) {
      assert.ok(model.id in config.provider.reva.models, `the opencode setup names ${model.id}`);
    }
    assert.ok(!(await setup.innerText()).includes(secret), 'the setup guide never shows the key');

    await ready.getByRole('button', { name: 'I have copied my key' }).click();
    const table = page.getByRole('table', { name: 'Your access keys' });
    await table.getByRole('row', { name: new RegExp(keyName) }).waitFor();
    assert.ok(!(await page.locator('body').innerText()).includes(secret), 'the key is shown only once');

    await table.getByRole('button', { name: `Revoke ${keyName}` }).click();
    await page.getByText(`Revoked "${keyName}"`).waitFor();
    assert.equal((await withKey(secret)).status, 401, 'a revoked key stops working at once');
  });
});

test('a student in no batch sees that on Home and asks to be added', async (t) => {
  const api = await Api.signIn(loner());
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
    const row = page.getByRole('list', { name: 'Graded assignments' }).getByRole('listitem').filter({ hasText: labTitle });
    await row.waitFor();
    assert.match(await row.innerText(), /2 \/ 2/);
  });
});

test('lab notebook: instructions, notebook and AI side by side, with the next GPU turn', async (t) => {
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
  const seat = await api.expect(200, 'POST', `/api/notebooks/labs/${lab}/seat`);
  assert.ok(['planned', 'notified', 'active', 'waiting', 'none'].includes(seat.phase));
  assert.equal(seat.notice_minutes, 5);
  if (seat.phase === 'planned') {
    assert.ok(seat.starts_at, 'a planned turn says when it starts');
  }
});

test('lab notebook: notice five minutes before the GPU turn, then the student gives the seat back', async (t) => {
  const lab = needState('labId');
  const teacher = await Api.signIn(mentor());
  const startsAt = new Date(Math.ceil((Date.now() + 180000) / 60000) * 60000);
  const booked = await teacher.expect(200, 'POST', '/api/planner/labs', {
    cohortId: needState('cohortId'),
    assignmentId: null,
    labId: lab,
    labVersion: 1,
    startsAt: startsAt.toISOString(),
    minutes: 60,
    repeatWeeks: 0,
  });
  const reservation = booked.reservations[0];
  assert.equal(reservation.state, 'confirmed');
  const turns = await teacher.get(`/api/planner/reservations/${reservation.id}/turns`);
  const opening = turns.filter((turn) => turn.userId !== null && new Date(turn.startsAt).getTime() === startsAt.getTime());
  assert.ok(opening.length > 0, 'the first group has GPU turns at the start of the lab');
  const live = await teacher.get(`/api/planner/reservations/${reservation.id}/live`);
  const named = live.students.find((item) => item.userId === opening[0].userId);
  assert.ok(named, 'the live class lists the student of the first turn');
  const person = students().find((item) => item.display_name === named.name);
  assert.ok(person, `${named.name} is a generated student account`);
  const first = { person, api: await Api.signIn(person) };
  let notified = null;
  while (Date.now() < startsAt.getTime() - 30000) {
    notified = await first.api.expect(200, 'POST', `/api/notebooks/labs/${lab}/seat`);
    if (notified.phase === 'notified') {
      break;
    }
    await new Promise((resolve) => setTimeout(resolve, 2000));
  }
  assert.ok(notified, 'the seat endpoint was polled before the turn started');
  assert.equal(notified.phase, 'notified', `the first-group student is told about the turn ahead: ${JSON.stringify(notified)}`);
  assert.equal(new Date(notified.starts_at).getTime(), startsAt.getTime());
  saveState({ liveReservation: reservation.id, liveStudent: person.username });
  await withPage(first.person, t, async (page) => {
    await page.getByRole('navigation', { name: 'Studio' }).getByRole('link', { name: 'My labs' }).click();
    await page.getByRole('link', { name: `Open notebook for ${labTitle}` }).click();
    const seat = page.getByRole('region', { name: 'GPU seat' });
    await seat.getByText(/Your GPU turn starts at .*, in 5 minutes or less/).waitFor();
    const giveBack = seat.getByRole('button', { name: 'Give my seat back' });
    await giveBack.waitFor({ timeout: 300000 });
    await giveBack.click();
    await seat.getByText(/no GPU turn left|waiting for a spare GPU seat|runs on CPU/).waitFor({ timeout: 30000 });
  });
  const after = await first.api.expect(200, 'POST', `/api/notebooks/labs/${lab}/seat`);
  assert.notEqual(after.phase, 'active', 'after giving the seat back the notebook is not on the GPU');
});
