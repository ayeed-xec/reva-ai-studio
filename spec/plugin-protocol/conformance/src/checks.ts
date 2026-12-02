import { randomUUID } from 'node:crypto';
import { REPLAY_WINDOW_SECONDS, deliveryBody, signDelivery } from './deliveries.ts';
import type { FakeHost } from './fakeHost.ts';
import { checkManifest, type Manifest, type Route } from './manifest.ts';
import { sampleEventData } from './samples.ts';
import { generateSigningKey, hmacToken, requestClaims, signToken, unsignedToken, type SigningKey } from './tokens.ts';

export interface Target {
  readonly extensionUrl: string;
  readonly issuer: string;
  readonly hostKey: SigningKey;
  readonly secret: string;
}

export interface Check {
  readonly name: string;
  readonly run: () => Promise<string | undefined>;
}

export interface LoadedManifest {
  readonly manifest: Manifest | undefined;
  readonly problems: readonly string[];
}

interface Answer {
  readonly status: number;
  readonly contentType: string;
  readonly body: unknown;
}

type Claims = Readonly<Record<string, unknown>>;

const STRANGER = generateSigningKey('conformance-stranger');
const IMPOSTOR_SECRET = 'conformance-secret-the-extension-does-not-hold';

function now(): number {
  return Math.floor(Date.now() / 1000);
}

function parse(text: string): unknown {
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}

async function send(url: string, init: RequestInit = {}): Promise<Answer> {
  const response = await fetch(url, { ...init, redirect: 'manual', signal: AbortSignal.timeout(10_000) });
  return {
    status: response.status,
    contentType: response.headers.get('content-type') ?? '',
    body: parse(await response.text()),
  };
}

function field(body: unknown, name: string): unknown {
  return typeof body === 'object' && body !== null && name in body ? (body as Record<string, unknown>)[name] : undefined;
}

function refused(answer: Answer, status: 401 | 403, code: string): string | undefined {
  if (answer.status !== status) {
    return `answered ${String(answer.status)}, expected ${String(status)}`;
  }
  return field(answer.body, 'code') === code ? undefined : `answered ${String(status)} without the body {"code":"${code}","message":"..."}`;
}

function succeeded(answer: Answer): string | undefined {
  return answer.status >= 200 && answer.status < 300 ? undefined : `answered ${String(answer.status)}, expected 2xx`;
}

export async function loadManifest(target: Target): Promise<LoadedManifest> {
  const answer = await send(`${target.extensionUrl}/plugin.json`);
  if (answer.status !== 200) {
    return { manifest: undefined, problems: [`GET /plugin.json answered ${String(answer.status)}`] };
  }
  return checkManifest(answer.body, target.extensionUrl);
}

export function suite(target: Target, manifest: Manifest, host: FakeHost): Check[] {
  return [
    {
      name: 'GET /healthz answers ok without a token',
      run: async () => {
        const answer = await send(`${target.extensionUrl}/healthz`);
        return answer.status === 200 && field(answer.body, 'status') === 'ok'
          ? undefined
          : `answered ${String(answer.status)} with ${JSON.stringify(answer.body)}`;
      },
    },
    ...(manifest.routes ?? []).flatMap((route) => routeChecks(target, manifest, route)),
    ...moduleChecks(target, manifest),
    ...webhookChecks(target, manifest),
    ...callbackChecks(target, manifest),
    {
      name: 'the extension called the host only with its installation token',
      run: () =>
        Promise.resolve(
          host.refusedTokens === 0 ? undefined : `${String(host.refusedTokens)} host API calls carried a wrong or missing installation token`,
        ),
    },
  ];
}

function claimsFor(target: Target, manifest: Manifest, permissions: readonly string[], overrides: Claims = {}): Claims {
  return { ...requestClaims(target.issuer, manifest.id, { persona: 'faculty', permissions }, now()), ...overrides };
}

function forgedTokens(target: Target, manifest: Manifest, permission: string): readonly (readonly [string, () => string | undefined])[] {
  const claims = (overrides: Claims = {}) => claimsFor(target, manifest, [permission], overrides);
  return [
    ['a request without a token', () => undefined],
    ['an expired token', () => signToken(target.hostKey, claims({ iat: now() - 120, exp: now() - 60 }))],
    ['a token issued a minute in the future', () => signToken(target.hostKey, claims({ iat: now() + 60, exp: now() + 120 }))],
    ['a token that lives for an hour', () => signToken(target.hostKey, claims({ exp: now() + 3600 }))],
    ['a token signed by a key the host does not publish', () => signToken(STRANGER, claims())],
    ['a token signed by another key under the host key id', () => signToken({ ...STRANGER, kid: target.hostKey.kid }, claims())],
    ['an unsigned token', () => unsignedToken(claims())],
    ['a token signed with HS256', () => hmacToken(target.hostKey.jwk.x, target.hostKey.kid, claims())],
    ['a token for another extension', () => signToken(target.hostKey, claims({ aud: `${manifest.id}-other` }))],
    ['a token from another issuer', () => signToken(target.hostKey, claims({ iss: 'https://elsewhere.example.test' }))],
  ];
}

function routeChecks(target: Target, manifest: Manifest, route: Route): Check[] {
  const url = `${target.extensionUrl}${route.path.replace(/\{[a-z][a-z0-9_]*\}/g, 'conformance')}`;
  const label = `${route.method} ${route.path}`;
  const withBody = route.method !== 'GET' && route.method !== 'DELETE';
  const call = (token: string | undefined) =>
    send(url, {
      method: route.method,
      headers: {
        ...(token === undefined ? {} : { authorization: `Bearer ${token}` }),
        ...(withBody ? { 'content-type': 'application/json' } : {}),
      },
      ...(withBody ? { body: '{}' } : {}),
    });
  const refusals = forgedTokens(target, manifest, route.permission).map(([description, token]): Check => ({
    name: `${label} refuses ${description}`,
    run: async () => refused(await call(token()), 401, 'invalid_request_token'),
  }));
  const answerable = route.method === 'GET' && !route.path.includes('{');
  return [
    ...refusals,
    {
      name: `${label} refuses a caller without ${route.permission}`,
      run: async () => refused(await call(signToken(target.hostKey, claimsFor(target, manifest, []))), 403, 'permission_required'),
    },
    ...(answerable
      ? [
          {
            name: `${label} answers a caller who holds ${route.permission}`,
            run: async () => succeeded(await call(signToken(target.hostKey, claimsFor(target, manifest, [route.permission])))),
          },
        ]
      : []),
  ];
}

function moduleChecks(target: Target, manifest: Manifest): Check[] {
  if (manifest.ui === undefined) {
    return [];
  }
  const url = `${target.extensionUrl}${manifest.ui.module}`;
  return [
    {
      name: `GET ${manifest.ui.module} serves the page module to a signed-in caller`,
      run: async () => {
        const token = signToken(target.hostKey, claimsFor(target, manifest, []));
        const answer = await send(url, { headers: { authorization: `Bearer ${token}` } });
        if (answer.status !== 200) {
          return `answered ${String(answer.status)}, expected 200`;
        }
        return /^(text|application)\/javascript\b/.test(answer.contentType) ? undefined : `served ${answer.contentType}, expected text/javascript`;
      },
    },
    {
      name: `GET ${manifest.ui.module} refuses a request without a token`,
      run: async () => refused(await send(url), 401, 'invalid_request_token'),
    },
  ];
}

function deliver(url: string, body: string, id: string, timestamp: number, secrets: readonly string[]): Promise<Answer> {
  const signed = signDelivery(secrets, id, timestamp, body);
  return send(url, { method: 'POST', headers: signed.headers, body: signed.body });
}

function newDelivery(type: string, data: Readonly<Record<string, unknown>>): { readonly id: string; readonly body: string } {
  const event = deliveryBody(type, data, new Date());
  return { id: event.id, body: JSON.stringify(event) };
}

function webhookChecks(target: Target, manifest: Manifest): Check[] {
  if (manifest.webhook === undefined) {
    return [];
  }
  const { path, events } = manifest.webhook;
  const url = `${target.extensionUrl}${path}`;
  const accepted = events.flatMap((type): Check[] => {
    const { id, body } = newDelivery(type, sampleEventData(type));
    const send = async () => succeeded(await deliver(url, body, id, now(), [target.secret]));
    return [
      { name: `POST ${path} accepts a signed ${type} delivery`, run: send },
      { name: `POST ${path} accepts the same ${type} delivery again`, run: send },
    ];
  });
  const type = events[0] ?? '';
  const fresh = () => newDelivery(type, sampleEventData(type));
  const refuse = (description: string, attempt: () => Promise<Answer>): Check => ({
    name: `POST ${path} refuses ${description}`,
    run: async () => refused(await attempt(), 401, 'invalid_delivery'),
  });
  return [
    ...accepted,
    {
      name: `POST ${path} accepts a delivery signed with a retired and the current secret`,
      run: async () => {
        const { id, body } = fresh();
        return succeeded(await deliver(url, body, id, now(), [IMPOSTOR_SECRET, target.secret]));
      },
    },
    refuse('a delivery without a signature', () => {
      const { id, body } = fresh();
      const headers = { 'content-type': 'application/json', 'studio-delivery-id': id, 'studio-delivery-timestamp': String(now()) };
      return send(url, { method: 'POST', headers, body });
    }),
    refuse('a delivery signed with another secret', () => {
      const { id, body } = fresh();
      return deliver(url, body, id, now(), [IMPOSTOR_SECRET]);
    }),
    refuse('a delivery whose body changed after signing', () => {
      const { id, body } = fresh();
      const signed = signDelivery([target.secret], id, now(), body);
      return send(url, { method: 'POST', headers: signed.headers, body: `${body.slice(0, -1)},"forged":true}` });
    }),
    refuse('a delivery signed more than five minutes ago', () => {
      const { id, body } = fresh();
      return deliver(url, body, id, now() - REPLAY_WINDOW_SECONDS - 60, [target.secret]);
    }),
    refuse('a delivery signed more than five minutes ahead', () => {
      const { id, body } = fresh();
      return deliver(url, body, id, now() + REPLAY_WINDOW_SECONDS + 60, [target.secret]);
    }),
    refuse('a delivery whose header id differs from its body', () => {
      const { body } = fresh();
      return deliver(url, body, randomUUID(), now(), [target.secret]);
    }),
  ];
}

function callbackChecks(target: Target, manifest: Manifest): Check[] {
  return (manifest.callbacks ?? []).flatMap((callback): Check[] => {
    const url = `${target.extensionUrl}${callback.path}`;
    const fired = () => newDelivery('schedule.fired', { schedule_id: randomUUID(), callback: callback.name, payload: {} });
    return [
      {
        name: `POST ${callback.path} accepts a signed callback for ${callback.name}`,
        run: async () => {
          const { id, body } = fired();
          return succeeded(await deliver(url, body, id, now(), [target.secret]));
        },
      },
      {
        name: `POST ${callback.path} refuses a callback signed with another secret`,
        run: async () => {
          const { id, body } = fired();
          return refused(await deliver(url, body, id, now(), [IMPOSTOR_SECRET]), 401, 'invalid_delivery');
        },
      },
    ];
  });
}
