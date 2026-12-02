#!/usr/bin/env node
import { randomUUID } from 'node:crypto';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { parseArgs } from 'node:util';
import type { Extension } from './extension.ts';
import { FakeHost } from './fakeHost.ts';
import type { Manifest, Page } from './manifest.ts';
import { serve } from './node.ts';
import { json, problem } from './responses.ts';
import { PERSONAS, type Persona } from './tokens.ts';

const DEV_USER = '00000000-0000-4000-8000-0000000000de';

const USAGE = `Run an extension against a fake REVA AI Studio host.

  studio-extension-dev <module> [--persona student] [--port 8000] [--host-port 7700]

<module> default-exports the Extension. Then:
  open    http://127.0.0.1:<host-port>/ext/<id>/<page>        to see a page as the persona
  call    http://127.0.0.1:<host-port>/api/ext/<id>/<path>     to call a route as the persona
  POST    http://127.0.0.1:<host-port>/dev/events/<type>       with the event data to deliver an event
  POST    http://127.0.0.1:<host-port>/dev/callbacks/<name>    with a payload to fire a callback
`;

interface Session {
  readonly manifest: Manifest;
  readonly host: FakeHost;
  readonly extensionUrl: string;
  readonly persona: Persona;
}

function escapeHtml(text: string): string {
  return text.replace(/[&<>"]/g, (character) => `&#${String(character.charCodeAt(0))};`);
}

function permissionsOf(manifest: Manifest, persona: Persona): string[] {
  return manifest.permissions.filter((permission) => permission.personas.includes(persona)).map((permission) => permission.name);
}

function preview(session: Session, page: Page, module: string): Response {
  const { manifest, persona } = session;
  const base = `/api/ext/${manifest.id}`;
  const studio = { extensionId: manifest.id, user: { id: DEV_USER, persona, permissions: permissionsOf(manifest, persona) } };
  const html = `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>${escapeHtml(`${page.label}, ${manifest.name}`)}</title>
<style>:root{--color-ink:#161922;--color-text:#1f2430;--color-muted:#5b6472;--color-line:#e3e5ea;--color-bg:#ffffff;--color-hover:#eef0f3;--color-action:#c2410c;--color-ok:#1f7a45;--color-ok-bg:#e5f4ea;--color-warn:#8a4b00;--color-warn-bg:#fff3dc;--color-err:#b42318;--color-err-bg:#fdeceb;--font-sans:Poppins,Roboto,ui-sans-serif,system-ui,sans-serif;--font-mono:"JetBrains Mono",ui-monospace,monospace;--radius-box:8px}body{margin:0;padding:24px;font-family:var(--font-sans);color:var(--color-text);background:var(--color-bg)}</style>
</head>
<body>
<main id="page"></main>
<script type="module">
const base = ${JSON.stringify(base)};
await import(base + ${JSON.stringify(module)});
const element = document.createElement(${JSON.stringify(page.element)});
element.studio = { ...${JSON.stringify(studio)}, fetch: (path, init) => fetch(base + path, init) };
document.getElementById('page').append(element);
</script>
</body>
</html>
`;
  return new Response(html, { headers: { 'content-type': 'text/html; charset=utf-8' } });
}

async function forward(session: Session, request: Request, path: string): Promise<Response> {
  const persona = PERSONAS.find((known) => known === (request.headers.get('studio-dev-persona') ?? session.persona));
  if (persona === undefined) {
    return problem(400, 'unknown_persona', `Set Studio-Dev-Persona to one of ${PERSONAS.join(', ')}.`);
  }
  const token = session.host.requestToken({ persona, permissions: permissionsOf(session.manifest, persona), userId: DEV_USER });
  const headers = new Headers({ authorization: `Bearer ${token}` });
  const contentType = request.headers.get('content-type');
  if (contentType !== null) {
    headers.set('content-type', contentType);
  }
  const body = request.method === 'GET' || request.method === 'HEAD' ? null : await request.arrayBuffer();
  return fetch(`${session.extensionUrl}${path}`, { method: request.method, headers, body });
}

async function deliver(session: Session, path: string, type: string, data: unknown): Promise<Response> {
  const payload = typeof data === 'object' && data !== null && !Array.isArray(data) ? (data as Readonly<Record<string, unknown>>) : {};
  const signed = session.host.signedDelivery(type, payload);
  const answer = await fetch(`${session.extensionUrl}${path}`, { method: 'POST', headers: signed.headers, body: signed.body });
  return json({ delivered: type, to: path, status: answer.status, answer: await answer.text() });
}

async function route(session: Session, request: Request): Promise<Response | undefined> {
  const { pathname } = new URL(request.url);
  const { manifest } = session;
  const proxied = `/api/ext/${manifest.id}`;
  if (pathname.startsWith(`${proxied}/`)) {
    return forward(session, request, pathname.slice(proxied.length));
  }
  const page = manifest.pages?.find((candidate) => pathname === `/ext/${manifest.id}/${candidate.path}`);
  if (page !== undefined && manifest.ui !== undefined) {
    return preview(session, page, manifest.ui.module);
  }
  const data: unknown = request.method === 'POST' ? await request.json().catch(() => ({})) : undefined;
  const event = /^\/dev\/events\/(.+)$/.exec(pathname)?.[1];
  if (event !== undefined && manifest.webhook !== undefined) {
    return deliver(session, manifest.webhook.path, event, data);
  }
  const callback = manifest.callbacks.find((candidate) => pathname === `/dev/callbacks/${candidate.name}`);
  if (callback !== undefined) {
    return deliver(session, callback.path, 'schedule.fired', { schedule_id: randomUUID(), callback: callback.name, payload: data ?? {} });
  }
  return undefined;
}

async function main(): Promise<void> {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: {
      persona: { type: 'string', default: 'student' },
      port: { type: 'string', default: '8000' },
      'host-port': { type: 'string', default: '7700' },
    },
  });
  const [file] = positionals;
  const persona = PERSONAS.find((known) => known === values.persona);
  if (file === undefined || persona === undefined) {
    process.stdout.write(USAGE);
    process.exitCode = 2;
    return;
  }
  const extension = ((await import(pathToFileURL(resolve(file)).href)) as { default: Extension }).default;
  const port = Number(values.port);
  const extensionUrl = `http://127.0.0.1:${String(port)}`;
  const manifest = extension.manifest(extensionUrl);
  const installation = {
    extensionId: manifest.id,
    hostPermissions: manifest.host_permissions,
    callbacks: manifest.callbacks.map((callback) => callback.name),
  };
  const host = await FakeHost.start(installation, Number(values['host-port']), (request, fake) =>
    route({ manifest, host: fake, extensionUrl, persona }, request),
  );
  await serve(await extension.handler(host.settingsFor(extensionUrl, port)), port, '127.0.0.1');
  const pages = (manifest.pages ?? []).map((page) => `  ${host.url}/ext/${manifest.id}/${page.path}\n`).join('');
  process.stdout.write(`${manifest.name} runs at ${extensionUrl} against a fake host at ${host.url}, as a ${persona}.\n${pages}`);
}

await main();
