import { afterEach, describe, expect, it } from 'vitest';
import { Extension, type RequestHandler } from '../src/extension.ts';
import { FakeHost } from '../src/fakeHost.ts';
import { json } from '../src/responses.ts';

const BASE = 'http://extension.test';
const hosts: FakeHost[] = [];

afterEach(async () => {
  await Promise.all(hosts.splice(0).map((host) => host.close()));
});

function notebookNotes(seen: string[]): Extension {
  return new Extension({
    id: 'notebook-notes',
    name: 'Notebook notes',
    version: '1.0.0',
    permissions: [{ name: 'notebook-notes.read', description: 'Read notes on a lab', personas: ['student'] }],
  })
    .route('GET', '/labs/{lab_id}/notes', 'notebook-notes.read', ({ params, caller }) =>
      Promise.resolve(json({ lab: params.lab_id, reader: caller.persona })),
    )
    .page({ path: 'notes', label: 'Notes', element: 'notebook-notes-page', permission: 'notebook-notes.read' })
    .module('/ui/notes.js', new URL('fixtures/notes.js', import.meta.url))
    .on('labs.lab_published', ({ delivery }) => {
      seen.push(`${delivery.type} ${String(delivery.data.title)}`);
      return Promise.resolve();
    })
    .callback('nightly', '/callbacks/nightly', ({ delivery }) => {
      seen.push(`${delivery.type} ${String(delivery.data.callback)}`);
      return Promise.resolve();
    });
}

async function running(extension: Extension): Promise<{ host: FakeHost; handle: RequestHandler }> {
  const manifest = extension.manifest(BASE);
  const callbacks = manifest.callbacks.map((callback) => callback.name);
  const host = await FakeHost.start({ extensionId: manifest.id, hostPermissions: [], callbacks });
  hosts.push(host);
  return { host, handle: await extension.handler(host.settingsFor(BASE, 8000)) };
}

function get(path: string, token?: string): Request {
  return new Request(`${BASE}${path}`, token === undefined ? {} : { headers: { authorization: `Bearer ${token}` } });
}

describe('Extension', () => {
  it('serves_a_manifest_that_declares_everything_it_registered', async () => {
    const { handle } = await running(notebookNotes([]));

    expect(await (await handle(get('/plugin.json'))).json()).toMatchObject({
      protocol: 'v1',
      id: 'notebook-notes',
      base_url: BASE,
      routes: [{ method: 'GET', path: '/labs/{lab_id}/notes', permission: 'notebook-notes.read' }],
      pages: [{ path: 'notes', element: 'notebook-notes-page' }],
      ui: { module: '/ui/notes.js' },
      webhook: { path: '/webhooks/studio', events: ['labs.lab_published'] },
      callbacks: [{ name: 'nightly', path: '/callbacks/nightly' }],
    });
  });

  it('answers_a_caller_who_holds_the_route_permission_with_the_path_parameters', async () => {
    const { host, handle } = await running(notebookNotes([]));
    const token = host.requestToken({ persona: 'student', permissions: ['notebook-notes.read'] });

    expect(await (await handle(get('/labs/transformers/notes', token))).json()).toEqual({ lab: 'transformers', reader: 'student' });
  });

  it('refuses_a_caller_without_the_route_permission', async () => {
    const { host, handle } = await running(notebookNotes([]));
    const response = await handle(get('/labs/transformers/notes', host.requestToken({ persona: 'faculty', permissions: [] })));

    expect(response.status).toBe(403);
    expect(await response.json()).toMatchObject({ code: 'permission_required' });
  });

  it('refuses_a_request_without_a_token_before_running_the_route', async () => {
    const { handle } = await running(notebookNotes([]));
    const response = await handle(get('/labs/transformers/notes'));

    expect(response.status).toBe(401);
    expect(await response.json()).toMatchObject({ code: 'invalid_request_token' });
  });

  it('serves_the_page_module_only_to_a_signed_in_caller', async () => {
    const { host, handle } = await running(notebookNotes([]));
    const served = await handle(get('/ui/notes.js', host.requestToken({ persona: 'student', permissions: [] })));

    expect(served.headers.get('content-type')).toBe('text/javascript; charset=utf-8');
    expect((await handle(get('/ui/notes.js'))).status).toBe(401);
  });

  it('hands_signed_events_and_callbacks_to_their_handlers', async () => {
    const seen: string[] = [];
    const { host, handle } = await running(notebookNotes(seen));
    const event = host.signedDelivery('labs.lab_published', { title: 'Attention from scratch' });
    const fired = host.signedDelivery('schedule.fired', { callback: 'nightly' });

    expect((await handle(new Request(`${BASE}/webhooks/studio`, { method: 'POST', ...event }))).status).toBe(204);
    expect((await handle(new Request(`${BASE}/callbacks/nightly`, { method: 'POST', ...fired }))).status).toBe(204);
    expect(seen).toEqual(['labs.lab_published Attention from scratch', 'schedule.fired nightly']);
  });

  it('refuses_a_delivery_whose_body_changed_after_signing', async () => {
    const seen: string[] = [];
    const { host, handle } = await running(notebookNotes(seen));
    const event = host.signedDelivery('labs.lab_published', { title: 'Attention from scratch' });
    const forged = event.body.replace('Attention', 'Tension');
    const response = await handle(new Request(`${BASE}/webhooks/studio`, { method: 'POST', headers: event.headers, body: forged }));

    expect(response.status).toBe(401);
    expect(seen).toEqual([]);
  });

  it('refuses_to_register_a_route_for_a_permission_it_does_not_define', () => {
    expect(() => notebookNotes([]).route('DELETE', '/notes', 'notebook-notes.delete', () => Promise.resolve(json({})))).toThrow(
      'DELETE /notes needs notebook-notes.delete, which notebook-notes does not define; add it to permissions.',
    );
  });
});
