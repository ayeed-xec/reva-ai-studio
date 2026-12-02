import { afterEach, describe, expect, it } from 'vitest';
import { FakeHost } from '../src/fakeHost.ts';
import { createHostClient } from '../src/host.ts';

const EVERY_HOST_PERMISSION = ['kv.read', 'kv.write', 'schedules.manage', 'events.publish'];
const hosts: FakeHost[] = [];

async function startHost(hostPermissions: readonly string[] = EVERY_HOST_PERMISSION): Promise<FakeHost> {
  const host = await FakeHost.start({ extensionId: 'lab-badges', hostPermissions, callbacks: ['weekly-digest'] });
  hosts.push(host);
  return host;
}

afterEach(async () => {
  await Promise.all(hosts.splice(0).map((host) => host.close()));
});

describe('the generated host client against the fake host', () => {
  it('reports_health_and_the_installation', async () => {
    const host = await startHost();
    const client = createHostClient(host.url, host.installationToken);

    expect((await client.GET('/api/extensions/v1/health')).data).toMatchObject({ status: 'ok', protocol: 'v1' });
    expect((await client.GET('/api/extensions/v1/installation')).data).toMatchObject({ extension_id: 'lab-badges' });
  });

  it('refuses_a_wrong_installation_token', async () => {
    const host = await startHost();
    const { error, response } = await createHostClient(host.url, 'stolen').GET('/api/extensions/v1/health');

    expect(response.status).toBe(401);
    expect(error).toMatchObject({ code: 'invalid_installation_token' });
  });

  it('refuses_a_write_the_installation_was_not_approved_for', async () => {
    const host = await startHost(['kv.read']);
    const client = createHostClient(host.url, host.installationToken);
    const { response } = await client.PUT('/api/extensions/v1/kv/{key}', { params: { path: { key: 'badges' } }, body: { value: [] } });

    expect(response.status).toBe(403);
  });

  it('stores_reads_lists_and_deletes_entries_with_versions', async () => {
    const host = await startHost();
    const client = createHostClient(host.url, host.installationToken);
    const key = { params: { path: { key: 'badges:student-1' } } };

    expect((await client.PUT('/api/extensions/v1/kv/{key}', { ...key, body: { value: ['full-marks'], if_version: 0 } })).data).toMatchObject({ version: 1 });
    expect((await client.PUT('/api/extensions/v1/kv/{key}', { ...key, body: { value: [], if_version: 0 } })).response.status).toBe(409);
    expect((await client.GET('/api/extensions/v1/kv/{key}', key)).data).toMatchObject({ value: ['full-marks'], version: 1 });
    expect((await client.GET('/api/extensions/v1/kv', { params: { query: { prefix: 'badges:' } } })).data).toEqual({ keys: ['badges:student-1'] });
    expect((await client.DELETE('/api/extensions/v1/kv/{key}', key)).response.status).toBe(204);
    expect((await client.GET('/api/extensions/v1/kv/{key}', key)).response.status).toBe(404);
  });

  it('creates_lists_and_deletes_schedules', async () => {
    const host = await startHost();
    const client = createHostClient(host.url, host.installationToken);
    const created = await client.POST('/api/extensions/v1/schedules', { body: { callback: 'weekly-digest', cron: '0 6 * * 1' } });
    const id = created.data?.id ?? '';

    expect(created.response.status).toBe(201);
    expect((await client.GET('/api/extensions/v1/schedules')).data?.schedules).toHaveLength(1);
    expect((await client.DELETE('/api/extensions/v1/schedules/{schedule_id}', { params: { path: { schedule_id: id } } })).response.status).toBe(204);
  });

  it('publishes_events_only_under_the_extension_id', async () => {
    const host = await startHost();
    const client = createHostClient(host.url, host.installationToken);

    expect((await client.POST('/api/extensions/v1/events', { body: { type: 'lab-badges.digest_ready', data: { awarded: 3 } } })).response.status).toBe(202);
    expect((await client.POST('/api/extensions/v1/events', { body: { type: 'grading.submission_graded', data: {} } })).response.status).toBe(422);
  });
});
