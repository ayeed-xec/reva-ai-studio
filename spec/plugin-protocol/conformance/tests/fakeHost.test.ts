import { describe, expect, it } from 'vitest';
import { FakeHost, type HostAnswer } from '../src/fakeHost.ts';
import { generateSigningKey } from '../src/tokens.ts';

const TOKEN = 'installation-token-for-tests';

function installedHost(hostPermissions: readonly string[]): FakeHost {
  const host = new FakeHost(TOKEN, [generateSigningKey('host-key').jwk]);
  host.install({ extensionId: 'lab-feedback', version: '1.0.0', hostPermissions, callbacks: ['nightly-digest'] });
  return host;
}

function call(host: FakeHost, method: string, path: string, body?: unknown, token = TOKEN): HostAnswer {
  return host.answer({ method, url: new URL(path, 'http://host.invalid'), authorization: `Bearer ${token}`, body });
}

describe('FakeHost', () => {
  it('publishes_its_key_set_without_a_token', () => {
    const host = installedHost([]);
    const answer = host.answer({
      method: 'GET',
      url: new URL('http://host.invalid/.well-known/jwks.json'),
      authorization: undefined,
      body: undefined,
    });

    expect(answer.status).toBe(200);
    expect(answer.body).toMatchObject({ keys: [{ kid: 'host-key', kty: 'OKP', crv: 'Ed25519' }] });
  });

  it('refuses_a_wrong_installation_token_and_counts_it', () => {
    const host = installedHost(['kv.read']);

    expect(call(host, 'GET', '/api/extensions/v1/health', undefined, 'stolen').status).toBe(401);
    expect(host.refusedTokens).toBe(1);
  });

  it('refuses_a_call_outside_the_approved_host_permissions', () => {
    const host = installedHost(['kv.read']);

    expect(call(host, 'PUT', '/api/extensions/v1/kv/counter', { value: 1 })).toMatchObject({
      status: 403,
      body: { code: 'host_permission_required' },
    });
  });

  it('versions_entries_and_refuses_a_stale_write', () => {
    const host = installedHost(['kv.read', 'kv.write']);

    expect(call(host, 'PUT', '/api/extensions/v1/kv/counter', { value: 1, if_version: 0 }).body).toMatchObject({ version: 1 });
    expect(call(host, 'PUT', '/api/extensions/v1/kv/counter', { value: 2, if_version: 1 }).body).toMatchObject({ version: 2, value: 2 });
    expect(call(host, 'PUT', '/api/extensions/v1/kv/counter', { value: 3, if_version: 1 }).status).toBe(409);
    expect(call(host, 'GET', '/api/extensions/v1/kv/counter').body).toMatchObject({ value: 2 });
  });

  it('pages_keys_in_order', () => {
    const host = installedHost(['kv.read', 'kv.write']);
    for (const key of ['lab:c', 'lab:a', 'other', 'lab:b']) {
      call(host, 'PUT', `/api/extensions/v1/kv/${key}`, { value: true });
    }

    expect(call(host, 'GET', '/api/extensions/v1/kv?prefix=lab:&limit=2').body).toEqual({ keys: ['lab:a', 'lab:b'], next_after: 'lab:b' });
    expect(call(host, 'GET', '/api/extensions/v1/kv?prefix=lab:&after=lab:b').body).toEqual({ keys: ['lab:c'] });
  });

  it('refuses_a_schedule_for_a_callback_the_manifest_does_not_declare', () => {
    const host = installedHost(['schedules.manage']);

    expect(call(host, 'POST', '/api/extensions/v1/schedules', { callback: 'hourly', delay_seconds: 60 }).status).toBe(422);
    expect(call(host, 'POST', '/api/extensions/v1/schedules', { callback: 'nightly-digest', cron: '0 2 * * *' }).status).toBe(201);
  });

  it('refuses_an_event_type_outside_the_extension_namespace', () => {
    const host = installedHost(['events.publish']);

    expect(call(host, 'POST', '/api/extensions/v1/events', { type: 'labs.lab_published', data: {} }).status).toBe(422);
    expect(call(host, 'POST', '/api/extensions/v1/events', { type: 'lab-feedback.form_closed', data: {} }).status).toBe(202);
  });
});
