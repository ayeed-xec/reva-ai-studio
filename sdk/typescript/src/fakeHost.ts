import { generateKeyPairSync, randomBytes, randomUUID, sign } from 'node:crypto';
import { signDelivery } from './deliveries.ts';
import { serve, type Listening } from './node.ts';
import { json, problem } from './responses.ts';
import type { Settings } from './settings.ts';
import type { Persona } from './tokens.ts';

const API = '/api/extensions/v1';
const KEY_PATTERN = /^[A-Za-z0-9._:-]{1,200}$/;
const MAX_VALUE_BYTES = 64 * 1024;

export interface FakeInstallation {
  readonly extensionId: string;
  readonly hostPermissions: readonly string[];
  readonly callbacks: readonly string[];
}

export interface FakeCaller {
  readonly persona: Persona;
  readonly permissions: readonly string[];
  readonly userId?: string;
}

export interface SignedDelivery {
  readonly headers: Readonly<Record<string, string>>;
  readonly body: string;
}

export type HostExtension = (request: Request, host: FakeHost) => Promise<Response | undefined>;

interface Entry {
  readonly key: string;
  readonly value: unknown;
  readonly version: number;
  readonly updated_at: string;
}

interface Route {
  readonly method: string;
  readonly pattern: RegExp;
  readonly permission: string | null;
  readonly answer: (request: Request, parameter: string) => Promise<Response>;
}

type Json = Readonly<Record<string, unknown>>;

function isObject(value: unknown): value is Json {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function stamp(date: Date): string {
  return date.toISOString().replace(/\.\d{3}Z$/, 'Z');
}

function unixNow(): number {
  return Math.floor(Date.now() / 1000);
}

function body(request: Request): Promise<unknown> {
  return request.json().catch(() => undefined);
}

function segment(value: object): string {
  return Buffer.from(JSON.stringify(value)).toString('base64url');
}

export class FakeHost {
  readonly installationToken = randomBytes(24).toString('base64url');
  readonly webhookSecret = randomBytes(32).toString('hex');
  readonly installation: FakeInstallation;
  readonly #keys = generateKeyPairSync('ed25519');
  readonly #kid = `fake-${randomBytes(4).toString('hex')}`;
  readonly #entries = new Map<string, Entry>();
  readonly #schedules = new Map<string, Json>();
  readonly #published: { readonly type: string; readonly data: Json }[] = [];
  readonly #routes: readonly Route[];
  #listening: Listening | undefined;

  private constructor(installation: FakeInstallation) {
    this.installation = installation;
    const immediate = (answer: () => Response) => () => Promise.resolve(answer());
    this.#routes = [
      { method: 'GET', pattern: new RegExp(`^${API}/health$`), permission: null, answer: immediate(() => json({ status: 'ok', protocol: 'v1', time: stamp(new Date()) })) },
      { method: 'GET', pattern: new RegExp(`^${API}/installation$`), permission: null, answer: immediate(() => this.#describeInstallation()) },
      { method: 'GET', pattern: new RegExp(`^${API}/kv$`), permission: 'kv.read', answer: (request) => Promise.resolve(this.#listKeys(new URL(request.url).searchParams)) },
      { method: 'GET', pattern: new RegExp(`^${API}/kv/([^/]+)$`), permission: 'kv.read', answer: (_, key) => Promise.resolve(this.#readEntry(key)) },
      { method: 'PUT', pattern: new RegExp(`^${API}/kv/([^/]+)$`), permission: 'kv.write', answer: async (request, key) => this.#writeEntry(key, await body(request)) },
      { method: 'DELETE', pattern: new RegExp(`^${API}/kv/([^/]+)$`), permission: 'kv.write', answer: (_, key) => Promise.resolve(this.#deleteEntry(key)) },
      { method: 'GET', pattern: new RegExp(`^${API}/schedules$`), permission: 'schedules.manage', answer: immediate(() => json({ schedules: [...this.#schedules.values()] })) },
      { method: 'POST', pattern: new RegExp(`^${API}/schedules$`), permission: 'schedules.manage', answer: async (request) => this.#createSchedule(await body(request)) },
      { method: 'DELETE', pattern: new RegExp(`^${API}/schedules/([^/]+)$`), permission: 'schedules.manage', answer: (_, id) => Promise.resolve(this.#deleteSchedule(id)) },
      { method: 'POST', pattern: new RegExp(`^${API}/events$`), permission: 'events.publish', answer: async (request) => this.#publish(await body(request)) },
    ];
  }

  static async start(installation: FakeInstallation, port = 0, extension?: HostExtension): Promise<FakeHost> {
    const host = new FakeHost(installation);
    host.#listening = await serve(async (request) => (await extension?.(request, host)) ?? host.answer(request), port, '127.0.0.1');
    return host;
  }

  get published(): readonly { readonly type: string; readonly data: Json }[] {
    return this.#published;
  }

  get url(): string {
    return this.#listening?.url ?? '';
  }

  settingsFor(extensionUrl: string, port: number): Settings {
    return { hostUrl: this.url, extensionUrl, installationToken: this.installationToken, webhookSecrets: [this.webhookSecret], port };
  }

  requestToken(caller: FakeCaller, now = unixNow()): string {
    const claims = {
      iss: this.url,
      aud: this.installation.extensionId,
      sub: caller.userId ?? randomUUID(),
      persona: caller.persona,
      permissions: caller.permissions,
      request_id: randomUUID(),
      iat: now,
      exp: now + 60,
    };
    const input = `${segment({ alg: 'EdDSA', typ: 'JWT', kid: this.#kid })}.${segment(claims)}`;
    return `${input}.${sign(null, Buffer.from(input), this.#keys.privateKey).toString('base64url')}`;
  }

  signedDelivery(type: string, data: Json, now = unixNow()): SignedDelivery {
    const id = randomUUID();
    const text = JSON.stringify({ id, type, occurred_at: stamp(new Date(now * 1000)), data });
    return { headers: signDelivery([this.webhookSecret], id, now, text), body: text };
  }

  async answer(request: Request): Promise<Response> {
    const { pathname } = new URL(request.url);
    if (request.method === 'GET' && pathname === '/.well-known/jwks.json') {
      const { x } = this.#keys.publicKey.export({ format: 'jwk' });
      return json({ keys: [{ kty: 'OKP', crv: 'Ed25519', kid: this.#kid, x, alg: 'EdDSA', use: 'sig' }] });
    }
    for (const route of this.#routes) {
      const match = route.method === request.method ? route.pattern.exec(pathname) : null;
      if (match !== null) {
        return this.#authorized(route, request, decodeURIComponent(match[1] ?? ''));
      }
    }
    return problem(404, 'not_found', `The host API has no ${request.method} ${pathname}.`);
  }

  async close(): Promise<void> {
    await this.#listening?.close();
  }

  #authorized(route: Route, request: Request, parameter: string): Promise<Response> {
    if (request.headers.get('authorization') !== `Bearer ${this.installationToken}`) {
      return Promise.resolve(problem(401, 'invalid_installation_token', 'Send the installation token from STUDIO_INSTALLATION_TOKEN as a bearer token.'));
    }
    if (route.permission !== null && !this.installation.hostPermissions.includes(route.permission)) {
      return Promise.resolve(problem(403, 'host_permission_required', `This call needs the ${route.permission} host permission; request it in the manifest.`));
    }
    return route.answer(request, parameter);
  }

  #describeInstallation(): Response {
    return json({
      id: '00000000-0000-4000-8000-000000000001',
      extension_id: this.installation.extensionId,
      version: '0.0.0',
      host_permissions: this.installation.hostPermissions,
      installed_at: stamp(new Date()),
    });
  }

  #listKeys(query: URLSearchParams): Response {
    const prefix = query.get('prefix') ?? '';
    const after = query.get('after') ?? '';
    const limit = Number(query.get('limit') ?? '100');
    const keys = [...this.#entries.keys()].filter((key) => key.startsWith(prefix) && key > after).sort();
    const page = keys.slice(0, limit);
    const last = page.at(-1);
    return json(keys.length > limit && last !== undefined ? { keys: page, next_after: last } : { keys: page });
  }

  #readEntry(key: string): Response {
    const entry = this.#entries.get(key);
    return entry === undefined ? problem(404, 'not_found', `No entry has the key ${key}.`) : json(entry);
  }

  #writeEntry(key: string, write: unknown): Response {
    if (!KEY_PATTERN.test(key)) {
      return problem(422, 'invalid_key', 'Keys are 1 to 200 letters, digits, dots, underscores, colons and hyphens.');
    }
    if (!isObject(write) || !('value' in write)) {
      return problem(400, 'invalid_body', 'Send a JSON object with a value.');
    }
    if (Buffer.byteLength(JSON.stringify(write.value)) > MAX_VALUE_BYTES) {
      return problem(413, 'value_too_large', 'Values are at most 64 KiB once encoded.');
    }
    const current = this.#entries.get(key)?.version ?? 0;
    if (typeof write.if_version === 'number' && write.if_version !== current) {
      return problem(409, 'version_conflict', `The entry is at version ${String(current)}, not ${String(write.if_version)}. Read it again and retry.`);
    }
    const entry: Entry = { key, value: write.value, version: current + 1, updated_at: stamp(new Date()) };
    this.#entries.set(key, entry);
    return json(entry);
  }

  #deleteEntry(key: string): Response {
    this.#entries.delete(key);
    return new Response(null, { status: 204 });
  }

  #createSchedule(request: unknown): Response {
    if (!isObject(request) || typeof request.callback !== 'string') {
      return problem(400, 'invalid_body', 'Send a JSON object with a callback name.');
    }
    if (!this.installation.callbacks.includes(request.callback)) {
      return problem(422, 'unknown_callback', `The manifest declares no callback named ${request.callback}.`);
    }
    const cron = typeof request.cron === 'string' ? request.cron : undefined;
    const delay = typeof request.delay_seconds === 'number' ? request.delay_seconds : undefined;
    if ((cron === undefined) === (delay === undefined)) {
      return problem(422, 'invalid_schedule', 'Give exactly one of cron and delay_seconds.');
    }
    const now = new Date();
    const schedule = {
      id: randomUUID(),
      callback: request.callback,
      ...(cron === undefined ? {} : { cron }),
      next_run_at: stamp(new Date(now.getTime() + (delay ?? 60) * 1000)),
      payload: isObject(request.payload) ? request.payload : {},
      created_at: stamp(now),
    };
    this.#schedules.set(schedule.id, schedule);
    return json(schedule, 201);
  }

  #deleteSchedule(id: string): Response {
    return this.#schedules.delete(id) ? new Response(null, { status: 204 }) : problem(404, 'not_found', `No schedule has the id ${id}.`);
  }

  #publish(event: unknown): Response {
    if (!isObject(event) || typeof event.type !== 'string' || !isObject(event.data)) {
      return problem(400, 'invalid_body', 'Send a JSON object with a type and a data object.');
    }
    if (!event.type.startsWith(`${this.installation.extensionId}.`)) {
      return problem(422, 'foreign_event_type', `Event types start with ${this.installation.extensionId}. followed by a name.`);
    }
    this.#published.push({ type: event.type, data: event.data });
    return json({ id: randomUUID() }, 202);
  }
}
