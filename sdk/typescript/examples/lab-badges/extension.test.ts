import { randomUUID } from 'node:crypto';
import { FakeHost, type RequestHandler } from '@reva-studio/extension';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import extension from './extension.ts';

const BASE = 'http://lab-badges.test';
const STUDENT = randomUUID();
const LAB = randomUUID();

let host: FakeHost;
let handle: RequestHandler;

beforeEach(async () => {
  const manifest = extension.manifest(BASE);
  host = await FakeHost.start({
    extensionId: manifest.id,
    hostPermissions: manifest.host_permissions,
    callbacks: manifest.callbacks.map((callback) => callback.name),
  });
  handle = await extension.handler(host.settingsFor(BASE, 8000));
});

afterEach(async () => {
  await host.close();
});

async function deliver(type: string, data: Readonly<Record<string, unknown>>, path = '/webhooks/studio'): Promise<number> {
  const signed = host.signedDelivery(type, data);
  return (await handle(new Request(`${BASE}${path}`, { method: 'POST', headers: signed.headers, body: signed.body }))).status;
}

async function badgesSeenBy(userId: string): Promise<unknown> {
  const token = host.requestToken({ persona: 'student', permissions: ['lab-badges.view'], userId });
  return (await handle(new Request(`${BASE}/badges`, { headers: { authorization: `Bearer ${token}` } }))).json();
}

function graded(score: number): Readonly<Record<string, unknown>> {
  return { submission_id: randomUUID(), lab_id: LAB, student_id: STUDENT, score, max_score: 10 };
}

describe('lab-badges', () => {
  it('awards_a_badge_named_after_the_lab_for_full_marks', async () => {
    await deliver('labs.lab_published', { lab_id: LAB, version: 1, title: 'Attention from scratch' });
    await deliver('grading.submission_graded', graded(10));

    expect(await badgesSeenBy(STUDENT)).toMatchObject({ badges: [{ lab_id: LAB, lab_title: 'Attention from scratch' }] });
  });

  it('awards_nothing_below_full_marks', async () => {
    await deliver('grading.submission_graded', graded(9.5));

    expect(await badgesSeenBy(STUDENT)).toEqual({ badges: [] });
  });

  it('awards_one_badge_per_lab_when_full_marks_arrive_twice', async () => {
    await deliver('grading.submission_graded', graded(10));
    await deliver('grading.submission_graded', graded(10));

    expect(await badgesSeenBy(STUDENT)).toMatchObject({ badges: [{ lab_id: LAB }] });
  });

  it('shows_a_student_only_their_own_badges', async () => {
    await deliver('grading.submission_graded', graded(10));

    expect(await badgesSeenBy(randomUUID())).toEqual({ badges: [] });
  });

  it('publishes_the_count_of_badges_awarded_in_the_week', async () => {
    await deliver('grading.submission_graded', graded(10));
    const fired = { schedule_id: randomUUID(), callback: 'weekly-digest', payload: {} };

    expect(await deliver('schedule.fired', fired, '/callbacks/weekly-digest')).toBe(204);
    expect(host.published).toEqual([
      { type: 'lab-badges.digest_ready', data: expect.objectContaining({ badges_awarded: 1, students: 1 }) as unknown },
    ]);
  });

  it('starts_the_weekly_digest_once', async () => {
    const token = host.requestToken({ persona: 'admin', permissions: ['lab-badges.manage'] });
    const start = () => handle(new Request(`${BASE}/digest`, { method: 'POST', headers: { authorization: `Bearer ${token}` } }));

    expect((await start()).status).toBe(201);
    expect((await start()).status).toBe(200);
  });
});
