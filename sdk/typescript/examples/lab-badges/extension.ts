import { Extension, json, problem, type DeliveryContext, type HostClient } from '@reva-studio/extension';

interface Badge {
  readonly lab_id: string;
  readonly lab_title: string;
  readonly awarded_at: string;
}

interface Stored<T> {
  readonly value: T;
  readonly version: number;
}

const WEEK_MS = 7 * 24 * 60 * 60 * 1000;
const WRITE_ATTEMPTS = 3;
const DIGEST = { name: 'weekly-digest', path: '/callbacks/weekly-digest', cron: '0 6 * * 1' } as const;

function isBadge(value: unknown): value is Badge {
  return (
    typeof value === 'object' &&
    value !== null &&
    'lab_id' in value &&
    typeof value.lab_id === 'string' &&
    'lab_title' in value &&
    typeof value.lab_title === 'string' &&
    'awarded_at' in value &&
    typeof value.awarded_at === 'string'
  );
}

async function read(host: HostClient, key: string): Promise<Stored<unknown> | undefined> {
  const { data, response } = await host.GET('/api/extensions/v1/kv/{key}', { params: { path: { key } } });
  if (response.status === 404) {
    return undefined;
  }
  if (data === undefined) {
    throw new Error(`Reading ${key} from the host answered ${String(response.status)}.`);
  }
  return { value: data.value, version: data.version };
}

async function badgesOf(host: HostClient, studentId: string): Promise<Stored<Badge[]>> {
  const stored = await read(host, `badges:${studentId}`);
  const value = Array.isArray(stored?.value) ? stored.value.filter(isBadge) : [];
  return { value, version: stored?.version ?? 0 };
}

async function labTitle(host: HostClient, labId: string): Promise<string> {
  const stored = await read(host, `lab:${labId}`);
  return typeof stored?.value === 'string' ? stored.value : 'Untitled lab';
}

async function award(host: HostClient, studentId: string, labId: string, awardedAt: string): Promise<void> {
  const title = await labTitle(host, labId);
  for (let attempt = 1; attempt <= WRITE_ATTEMPTS; attempt += 1) {
    const badges = await badgesOf(host, studentId);
    if (badges.value.some((badge) => badge.lab_id === labId)) {
      return;
    }
    const value = [...badges.value, { lab_id: labId, lab_title: title, awarded_at: awardedAt }];
    const { response } = await host.PUT('/api/extensions/v1/kv/{key}', {
      params: { path: { key: `badges:${studentId}` } },
      body: { value, if_version: badges.version },
    });
    if (response.ok) {
      return;
    }
    if (response.status !== 409) {
      throw new Error(`Saving a badge for student ${studentId} answered ${String(response.status)}.`);
    }
  }
  throw new Error(`Saving a badge for student ${studentId} lost to other writes ${String(WRITE_ATTEMPTS)} times; the host will deliver the event again.`);
}

async function badgeKeys(host: HostClient): Promise<string[]> {
  const keys: string[] = [];
  let after: string | undefined;
  do {
    const query = { prefix: 'badges:', ...(after === undefined ? {} : { after }) };
    const { data, response } = await host.GET('/api/extensions/v1/kv', { params: { query } });
    if (data === undefined) {
      throw new Error(`Listing badges answered ${String(response.status)}.`);
    }
    keys.push(...data.keys);
    after = data.next_after;
  } while (after !== undefined);
  return keys;
}

async function publishDigest({ delivery, host }: DeliveryContext): Promise<void> {
  const since = Date.parse(delivery.occurredAt) - WEEK_MS;
  const students = await Promise.all((await badgeKeys(host)).map((key) => badgesOf(host, key.slice('badges:'.length))));
  const recent = students.map((badges) => badges.value.filter((badge) => Date.parse(badge.awarded_at) >= since).length);
  const data = {
    week_ending: delivery.occurredAt,
    badges_awarded: recent.reduce((sum, count) => sum + count, 0),
    students: recent.filter((count) => count > 0).length,
  };
  const { response } = await host.POST('/api/extensions/v1/events', { body: { type: 'lab-badges.digest_ready', data } });
  if (!response.ok) {
    throw new Error(`Publishing the weekly digest answered ${String(response.status)}.`);
  }
}

export default new Extension({
  id: 'lab-badges',
  name: 'Lab badges',
  version: '1.0.0',
  description: 'Awards a badge to a student who scores full marks on a lab, and publishes a weekly count of badges awarded.',
  permissions: [
    { name: 'lab-badges.view', description: 'See your own lab badges', personas: ['student'] },
    { name: 'lab-badges.manage', description: 'Start the weekly badge digest', personas: ['admin'] },
  ],
  hostPermissions: ['kv.read', 'kv.write', 'schedules.manage', 'events.publish', 'labs.open', 'grading.review'],
})
  .route('GET', '/badges', 'lab-badges.view', async ({ caller, host }) => json({ badges: (await badgesOf(host, caller.userId)).value }))
  .route('POST', '/digest', 'lab-badges.manage', async ({ host }) => {
    const { data: existing } = await host.GET('/api/extensions/v1/schedules');
    const running = existing?.schedules.find((schedule) => schedule.callback === DIGEST.name);
    if (running !== undefined) {
      return json(running);
    }
    const { data, response } = await host.POST('/api/extensions/v1/schedules', { body: { callback: DIGEST.name, cron: DIGEST.cron } });
    return data === undefined
      ? problem(502, 'schedule_refused', `The host refused the weekly digest schedule with ${String(response.status)}. Try again later.`)
      : json(data, 201);
  })
  .page({ path: 'badges', label: 'Lab badges', element: 'lab-badges-page', permission: 'lab-badges.view' })
  .module('/ui/badges.js', new URL('ui/badges.js', import.meta.url))
  .on('labs.lab_published', async ({ delivery, host }) => {
    const { lab_id: labId, title } = delivery.data;
    if (typeof labId !== 'string' || typeof title !== 'string') {
      throw new Error(`labs.lab_published ${delivery.id} lacks lab_id or title.`);
    }
    const { response } = await host.PUT('/api/extensions/v1/kv/{key}', { params: { path: { key: `lab:${labId}` } }, body: { value: title } });
    if (!response.ok) {
      throw new Error(`Saving the title of lab ${labId} answered ${String(response.status)}.`);
    }
  })
  .on('grading.submission_graded', async ({ delivery, host }) => {
    const { student_id: studentId, lab_id: labId, score, max_score: maxScore } = delivery.data;
    if (typeof studentId !== 'string' || typeof labId !== 'string' || typeof score !== 'number' || typeof maxScore !== 'number') {
      throw new Error(`grading.submission_graded ${delivery.id} lacks student_id, lab_id, score or max_score.`);
    }
    if (score >= maxScore) {
      await award(host, studentId, labId, delivery.occurredAt);
    }
  })
  .callback(DIGEST.name, DIGEST.path, publishDigest);
