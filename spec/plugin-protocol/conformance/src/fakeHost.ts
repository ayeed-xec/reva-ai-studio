import { randomUUID } from 'node:crypto';
import { createServer, type IncomingMessage } from 'node:http';
import type { AddressInfo } from 'node:net';
import type { PublicJwk } from './tokens.ts';

const MAX_VALUE_BYTES = 64 * 1024;
const KEY_PATTERN = /^[A-Za-z0-9._:-]{1,200}$/;
const API = '/api/extensions/v1';

export interface Installation {
  readonly extensionId: string;
  readonly version: string;
  readonly hostPermissions: readonly string[];
  readonly callbacks: readonly string[];
}

export interface HostRequest {
  readonly method: string;
  readonly url: URL;
  readonly authorization: string | undefined;
  readonly body: unknown;
}

export interface HostAnswer {
  readonly status: number;
  readonly body?: unknown;
}

export interface RunningHost {
  readonly url: string;
  close(): Promise<void>;
}

interface Entry {
  readonly key: string;
  readonly value: unknown;
  readonly version: number;
  readonly updated_at: string;
}

interface Schedule {
  readonly id: string;
  readonly callback: string;
  readonly cron?: string;
  readonly next_run_at: string;
  readonly payload: Readonly<Record<string, unknown>>;
  readonly created_at: string;
}

interface Route {
  readonly method: string;
  readonly pattern: RegExp;
  readonly permission: string | null;
  readonly answer: (request: HostRequest, parameter: string) => HostAnswer;
}

function problem(status: number, code: string, message: string): HostAnswer {
  return { status, body: { code, message } };
}

function isObject(value: unknown): value is Readonly<Record<string, unknown>> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function stamp(date: Date): string {
  return date.toISOString().replace(/\.\d{3}Z$/, 'Z');
}

export class FakeHost {
  readonly #installationToken: string;
  readonly #keys: readonly PublicJwk[];
  readonly #entries = new Map<string, Entry>();
  readonly #schedules = new Map<string, Schedule>();
  readonly #routes: readonly Route[];
  #installation: Installation | undefined;
  #refusedTokens = 0;

  constructor(installationToken: string, keys: readonly PublicJwk[]) {
    this.#installationToken = installationToken;
    this.#keys = keys;
    this.#routes = [
      { method: 'GET', pattern: new RegExp(`^${API}/health$`), permission: null, answer: () => ({ status: 200, body: { status: 'ok', protocol: 'v1', time: stamp(new Date()) } }) },
      { method: 'GET', pattern: new RegExp(`^${API}/installation$`), permission: null, answer: () => this.#describeInstallation() },
      { method: 'GET', pattern: new RegExp(`^${API}/kv$`), permission: 'kv.read', answer: (request) => this.#listKeys(request.url.searchParams) },
      { method: 'GET', pattern: new RegExp(`^${API}/kv/([^/]+)$`), permission: 'kv.read', answer: (_, key) => this.#readEntry(key) },
      { method: 'PUT', pattern: new RegExp(`^${API}/kv/([^/]+)$`), permission: 'kv.write', answer: (request, key) => this.#writeEntry(key, request.body) },
      { method: 'DELETE', pattern: new RegExp(`^${API}/kv/([^/]+)$`), permission: 'kv.write', answer: (_, key) => this.#deleteEntry(key) },
      { method: 'GET', pattern: new RegExp(`^${API}/schedules$`), permission: 'schedules.manage', answer: () => ({ status: 200, body: { schedules: [...this.#schedules.values()] } }) },
      { method: 'POST', pattern: new RegExp(`^${API}/schedules$`), permission: 'schedules.manage', answer: (request) => this.#createSchedule(request.body) },
      { method: 'DELETE', pattern: new RegExp(`^${API}/schedules/([^/]+)$`), permission: 'schedules.manage', answer: (_, id) => this.#deleteSchedule(id) },
      { method: 'POST', pattern: new RegExp(`^${API}/events$`), permission: 'events.publish', answer: (request) => this.#publish(request.body) },
    ];
  }

  get refusedTokens(): number {
    return this.#refusedTokens;
  }

  install(installation: Installation): void {
    this.#installation = installation;
  }

  answer(request: HostRequest): HostAnswer {
    if (request.method === 'GET' && request.url.pathname === '/.well-known/jwks.json') {
      return { status: 200, body: { keys: this.#keys } };
    }
    for (const route of this.#routes) {
      const match = route.method === request.method ? route.pattern.exec(request.url.pathname) : null;
      if (match !== null) {
        return this.#authorized(route, request, decodeURIComponent(match[1] ?? ''));
      }
    }
    return problem(404, 'not_found', `The host API has no ${request.method} ${request.url.pathname}.`);
  }

  async listen(port: number): Promise<RunningHost> {
    const server = createServer((incoming, outgoing) => {
      void readJson(incoming).then((body) => {
        const answer = this.answer({
          method: incoming.method ?? 'GET',
          url: new URL(incoming.url ?? '/', 'http://host.invalid'),
          authorization: incoming.headers.authorization,
          body,
        });
        outgoing.writeHead(answer.status, answer.body === undefined ? {} : { 'content-type': 'application/json' });
        outgoing.end(answer.body === undefined ? undefined : JSON.stringify(answer.body));
      });
    });
    await new Promise<void>((resolve) => server.listen(port, '127.0.0.1', resolve));
    const { port: bound } = server.address() as AddressInfo;
    return {
      url: `http://127.0.0.1:${String(bound)}`,
      close: () => new Promise<void>((resolve) => server.close(() => { resolve(); })),
    };
  }

  #authorized(route: Route, request: HostRequest, parameter: string): HostAnswer {
    if (request.authorization !== `Bearer ${this.#installationToken}`) {
      this.#refusedTokens += 1;
      return problem(401, 'invalid_installation_token', 'Send the installation token from STUDIO_INSTALLATION_TOKEN as a bearer token.');
    }
    if (route.permission !== null && !(this.#installation?.hostPermissions.includes(route.permission) ?? false)) {
      return problem(403, 'host_permission_required', `This call needs the ${route.permission} host permission; request it in the manifest.`);
    }
    return route.answer(request, parameter);
  }

  #describeInstallation(): HostAnswer {
    if (this.#installation === undefined) {
      return problem(401, 'installation_pending', 'An admin has not approved the installation yet.');
    }
    return {
      status: 200,
      body: {
        id: '00000000-0000-4000-8000-000000000001',
        extension_id: this.#installation.extensionId,
        version: this.#installation.version,
        host_permissions: this.#installation.hostPermissions,
        installed_at: stamp(new Date()),
      },
    };
  }

  #listKeys(query: URLSearchParams): HostAnswer {
    const prefix = query.get('prefix') ?? '';
    const after = query.get('after') ?? '';
    const limit = Number(query.get('limit') ?? '100');
    const keys = [...this.#entries.keys()].filter((key) => key.startsWith(prefix) && key > after).sort();
    const page = keys.slice(0, limit);
    const last = page.at(-1);
    return { status: 200, body: keys.length > limit && last !== undefined ? { keys: page, next_after: last } : { keys: page } };
  }

  #readEntry(key: string): HostAnswer {
    const entry = this.#entries.get(key);
    return entry === undefined ? problem(404, 'not_found', `No entry has the key ${key}.`) : { status: 200, body: entry };
  }

  #writeEntry(key: string, body: unknown): HostAnswer {
    if (!KEY_PATTERN.test(key)) {
      return problem(422, 'invalid_key', 'Keys are 1 to 200 letters, digits, dots, underscores, colons and hyphens.');
    }
    if (!isObject(body) || !('value' in body)) {
      return problem(400, 'invalid_body', 'Send a JSON object with a value.');
    }
    if (Buffer.byteLength(JSON.stringify(body.value)) > MAX_VALUE_BYTES) {
      return problem(413, 'value_too_large', 'Values are at most 64 KiB once encoded.');
    }
    const current = this.#entries.get(key)?.version ?? 0;
    if (typeof body.if_version === 'number' && body.if_version !== current) {
      return problem(409, 'version_conflict', `The entry is at version ${String(current)}, not ${String(body.if_version)}. Read it again and retry.`);
    }
    const entry: Entry = { key, value: body.value, version: current + 1, updated_at: stamp(new Date()) };
    this.#entries.set(key, entry);
    return { status: 200, body: entry };
  }

  #deleteEntry(key: string): HostAnswer {
    this.#entries.delete(key);
    return { status: 204 };
  }

  #createSchedule(body: unknown): HostAnswer {
    if (!isObject(body) || typeof body.callback !== 'string') {
      return problem(400, 'invalid_body', 'Send a JSON object with a callback name.');
    }
    if (!(this.#installation?.callbacks.includes(body.callback) ?? false)) {
      return problem(422, 'unknown_callback', `The manifest declares no callback named ${body.callback}.`);
    }
    const cron = typeof body.cron === 'string' ? body.cron : undefined;
    const delay = typeof body.delay_seconds === 'number' ? body.delay_seconds : undefined;
    if ((cron === undefined) === (delay === undefined)) {
      return problem(422, 'invalid_schedule', 'Give exactly one of cron and delay_seconds.');
    }
    const now = new Date();
    const schedule: Schedule = {
      id: randomUUID(),
      callback: body.callback,
      ...(cron === undefined ? {} : { cron }),
      next_run_at: stamp(new Date(now.getTime() + (delay ?? 60) * 1000)),
      payload: isObject(body.payload) ? body.payload : {},
      created_at: stamp(now),
    };
    this.#schedules.set(schedule.id, schedule);
    return { status: 201, body: schedule };
  }

  #deleteSchedule(id: string): HostAnswer {
    return this.#schedules.delete(id) ? { status: 204 } : problem(404, 'not_found', `No schedule has the id ${id}.`);
  }

  #publish(body: unknown): HostAnswer {
    if (!isObject(body) || typeof body.type !== 'string' || !isObject(body.data)) {
      return problem(400, 'invalid_body', 'Send a JSON object with a type and a data object.');
    }
    const owner = this.#installation?.extensionId ?? '';
    if (!body.type.startsWith(`${owner}.`)) {
      return problem(422, 'foreign_event_type', `Event types start with ${owner}. followed by a name.`);
    }
    return { status: 202, body: { id: randomUUID() } };
  }
}

async function readJson(incoming: IncomingMessage): Promise<unknown> {
  const chunks: Buffer[] = [];
  for await (const chunk of incoming) {
    chunks.push(chunk as Buffer);
  }
  const text = Buffer.concat(chunks).toString('utf8');
  if (text === '') {
    return undefined;
  }
  try {
    return JSON.parse(text) as unknown;
  } catch {
    return text;
  }
}
