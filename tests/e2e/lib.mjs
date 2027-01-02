import { createRequire } from 'node:module';
import { readFileSync, writeFileSync, existsSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';

const require = createRequire(import.meta.url);
const { chromium } = require('playwright');

export const host = process.env.E2E_HOST ?? 'http://127.0.0.1:8787';
export const directory = process.env.E2E_DIR ?? assert.fail('E2E_DIR must name the directory tests/e2e/host.sh wrote');
export const artifacts = process.env.E2E_ARTIFACTS ?? join(directory, 'artifacts');
const tracing = process.env.E2E_TRACE ?? 'off';
if (!['off', 'on', 'retain-on-failure'].includes(tracing)) {
  throw new Error(`E2E_TRACE must be off, on or retain-on-failure, not ${tracing}`);
}

const accounts = JSON.parse(readFileSync(join(directory, 'accounts.json'), 'utf8'));

export function account(username) {
  const found = accounts.find((item) => item.username === username);
  assert.ok(found, `no generated account named ${username}`);
  return found;
}

export const admin = () => account('e2e-admin');
export const mentor = () => account('e2e-mentor-1');
export const otherMentor = () => account('e2e-mentor-2');
export const students = () => accounts.filter((item) => item.role === 'student');
export const loner = () => account('e2e-loner');
export const leaver = () => account('e2e-leaver');
export const rosterCsv = join(directory, 'roster.csv');

const statePath = join(directory, 'state.json');

export function readState() {
  return existsSync(statePath) ? JSON.parse(readFileSync(statePath, 'utf8')) : {};
}

export function saveState(changes) {
  writeFileSync(statePath, JSON.stringify({ ...readState(), ...changes }, null, 2));
}

export function needState(key) {
  const value = readState()[key];
  assert.ok(value !== undefined, `the earlier journey did not record ${key}; run the journeys in order`);
  return value;
}

export class Api {
  constructor(cookie) {
    this.cookie = cookie;
  }

  static async signIn(person) {
    const answer = await fetch(`${host}/api/auth/local/sign-in`, {
      method: 'POST',
      headers: { 'content-type': 'application/json', origin: host },
      body: JSON.stringify({ username: person.username, password: person.password }),
    });
    assert.equal(answer.status, 204, `${person.username} could not sign in: ${await answer.text()}`);
    const cookie = answer.headers
      .getSetCookie()
      .map((line) => line.split(';')[0])
      .join('; ');
    return new Api(cookie);
  }

  async call(method, path, body) {
    const headers = { cookie: this.cookie, origin: host };
    if (body !== undefined) {
      headers['content-type'] = 'application/json';
    }
    const answer = await fetch(`${host}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
    });
    const text = await answer.text();
    let json = null;
    try {
      json = text === '' ? null : JSON.parse(text);
    } catch {
      json = text;
    }
    return { status: answer.status, body: json };
  }

  async expect(status, method, path, body) {
    const answer = await this.call(method, path, body);
    assert.equal(answer.status, status, `${method} ${path} answered ${answer.status}: ${JSON.stringify(answer.body)}`);
    return answer.body;
  }

  get(path) {
    return this.expect(200, 'GET', path);
  }
}

function fileName(test) {
  return `${test.name}`.replace(/[^a-z0-9]+/gi, '-').toLowerCase();
}

async function finish(session, test, failed) {
  try {
    if (failed) {
      mkdirSync(artifacts, { recursive: true });
      await session.page?.screenshot({ path: join(artifacts, `${fileName(test)}.png`), fullPage: true }).catch(() => {});
    }
    if (tracing === 'on' || (tracing === 'retain-on-failure' && failed)) {
      mkdirSync(artifacts, { recursive: true });
      await session.context?.tracing.stop({ path: join(artifacts, `${fileName(test)}.zip`) }).catch(() => {});
    } else if (tracing !== 'off') {
      await session.context?.tracing.stop().catch(() => {});
    }
  } finally {
    await session.browser.close();
  }
}

export async function signInAs(person, test = { name: `sign-in-${person.username}` }) {
  const session = { browser: await chromium.launch() };
  try {
    session.context = await session.browser.newContext({ acceptDownloads: true, timezoneId: 'Asia/Kolkata' });
    if (tracing !== 'off') {
      await session.context.tracing.start({ screenshots: true, snapshots: true });
    }
    session.page = await session.context.newPage();
    session.page.setDefaultTimeout(15000);
    await session.page.goto(`${host}/`);
    await session.page.getByLabel('Username').fill(person.username);
    await session.page.getByLabel('Password').fill(person.password);
    await session.page.getByRole('button', { name: 'Sign in' }).click();
    await session.page.getByRole('button', { name: /^Account menu for / }).waitFor();
  } catch (failure) {
    await finish(session, test, true);
    throw failure;
  }
  return session;
}

export async function withPage(person, test, body) {
  const session = await signInAs(person, test);
  let failed = false;
  try {
    await body(session.page, session.context);
  } catch (failure) {
    failed = true;
    throw failure;
  } finally {
    await finish(session, test, failed);
  }
}

export async function menuOf(page) {
  const nav = page.getByRole('navigation', { name: 'Studio' });
  await nav.getByRole('link').first().waitFor();
  const main = await nav.getByRole('list').first().getByRole('link').allInnerTexts();
  const group = async (name) => (await nav.getByRole('list', { name, exact: true }).getByRole('link').allInnerTexts()).map((text) => text.trim());
  return {
    main: main.map((text) => text.trim()),
    teaching: await group('Teaching'),
    personal: await group('Personal'),
    advanced: await group('Advanced'),
  };
}

export function localInput(date) {
  const pad = (value) => String(value).padStart(2, '0');
  const ist = new Date(date.getTime() + 330 * 60000);
  return `${ist.getUTCFullYear()}-${pad(ist.getUTCMonth() + 1)}-${pad(ist.getUTCDate())}T${pad(ist.getUTCHours())}:${pad(ist.getUTCMinutes())}`;
}

export function daysAhead(days, hourIst, minute = 0) {
  const now = new Date();
  const day = new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + days));
  return new Date(day.getTime() + (hourIst * 60 + minute - 330) * 60000);
}

export async function findInWeeks(page, locator, weeks = 3) {
  for (let week = 0; week <= weeks; week += 1) {
    const heading = page.locator('h2[aria-live="polite"]');
    await heading.waitFor();
    const shown = await heading.innerText();
    try {
      await locator.first().waitFor({ timeout: 2500 });
      return locator.first();
    } catch {
      await page.getByRole('button', { name: 'Next week' }).click();
      await page.waitForFunction(
        (before) =>
          document.querySelector('h2[aria-live="polite"]')?.textContent !== before,
        shown,
      );
    }
  }
  throw new Error('not found on the calendar in the coming weeks');
}
