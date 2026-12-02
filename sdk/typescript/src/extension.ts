import { readFile } from 'node:fs/promises';
import { DeliveryError, DeliveryVerifier, type Delivery } from './deliveries.ts';
import { createHostClient, type HostClient } from './host.ts';
import type { Manifest, Method, Page, PermissionDefinition } from './manifest.ts';
import { json, problem } from './responses.ts';
import type { Settings } from './settings.ts';
import { RemoteKeySet, RequestTokenError, RequestTokenVerifier, type Caller } from './tokens.ts';

export interface ExtensionDefinition {
  readonly id: string;
  readonly name: string;
  readonly version: string;
  readonly description?: string;
  readonly permissions: readonly PermissionDefinition[];
  readonly hostPermissions?: readonly string[];
  readonly webhookPath?: string;
}

export interface RouteContext {
  readonly caller: Caller;
  readonly params: Readonly<Record<string, string>>;
  readonly request: Request;
  readonly host: HostClient;
}

export interface DeliveryContext {
  readonly delivery: Delivery;
  readonly host: HostClient;
}

export type RouteHandler = (context: RouteContext) => Promise<Response>;
export type DeliveryHandler = (context: DeliveryContext) => Promise<void>;
export type RequestHandler = (request: Request) => Promise<Response>;

interface Route {
  readonly method: Method;
  readonly path: string;
  readonly permission: string;
  readonly pattern: RegExp;
  readonly names: readonly string[];
  readonly handle: RouteHandler;
}

interface Callback {
  readonly name: string;
  readonly path: string;
  readonly handle: DeliveryHandler;
}

interface Runtime {
  readonly tokens: RequestTokenVerifier;
  readonly deliveries: DeliveryVerifier;
  readonly host: HostClient;
  readonly manifest: Manifest;
  readonly moduleSource: string | undefined;
  readonly now: () => number;
}

const PARAMETER = /^\{([a-z][a-z0-9_]*)\}$/;

function compile(path: string): { readonly pattern: RegExp; readonly names: readonly string[] } {
  const names: string[] = [];
  const source = path
    .split('/')
    .map((segment) => {
      const name = PARAMETER.exec(segment)?.[1];
      if (name === undefined) {
        return segment.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
      }
      names.push(name);
      return '([^/]+)';
    })
    .join('/');
  return { pattern: new RegExp(`^${source}$`), names };
}

function unixNow(): number {
  return Math.floor(Date.now() / 1000);
}

export class Extension {
  readonly definition: ExtensionDefinition;
  readonly #routes: Route[] = [];
  readonly #pages: Page[] = [];
  readonly #subscriptions = new Map<string, DeliveryHandler>();
  readonly #callbacks: Callback[] = [];
  #module: { readonly path: string; readonly source: URL } | undefined;

  constructor(definition: ExtensionDefinition) {
    this.definition = definition;
  }

  route(method: Method, path: string, permission: string, handle: RouteHandler): this {
    this.#requireDefined(permission, `${method} ${path}`);
    this.#routes.push({ method, path, permission, handle, ...compile(path) });
    return this;
  }

  page(page: Page): this {
    this.#requireDefined(page.permission, `page ${page.path}`);
    this.#pages.push(page);
    return this;
  }

  module(path: string, source: URL): this {
    this.#module = { path, source };
    return this;
  }

  on(type: string, handle: DeliveryHandler): this {
    this.#subscriptions.set(type, handle);
    return this;
  }

  callback(name: string, path: string, handle: DeliveryHandler): this {
    this.#callbacks.push({ name, path, handle });
    return this;
  }

  manifest(baseUrl: string): Manifest {
    const { id, name, version, description, permissions, hostPermissions = [] } = this.definition;
    return {
      protocol: 'v1',
      id,
      name,
      version,
      base_url: baseUrl,
      ...(description === undefined ? {} : { description }),
      permissions,
      host_permissions: hostPermissions,
      routes: this.#routes.map(({ method, path, permission }) => ({ method, path, permission })),
      ...(this.#pages.length === 0 || this.#module === undefined ? {} : { pages: this.#pages, ui: { module: this.#module.path } }),
      ...(this.#subscriptions.size === 0 ? {} : { webhook: { path: this.#webhookPath(), events: [...this.#subscriptions.keys()] } }),
      callbacks: this.#callbacks.map((callback) => ({ name: callback.name, path: callback.path })),
    };
  }

  async handler(settings: Settings, now: () => number = unixNow): Promise<RequestHandler> {
    const runtime: Runtime = {
      tokens: new RequestTokenVerifier(settings.hostUrl, this.definition.id, new RemoteKeySet(`${settings.hostUrl}/.well-known/jwks.json`)),
      deliveries: new DeliveryVerifier(settings.webhookSecrets),
      host: createHostClient(settings.hostUrl, settings.installationToken),
      manifest: this.manifest(settings.extensionUrl),
      moduleSource: this.#module === undefined ? undefined : await readFile(this.#module.source, 'utf8'),
      now,
    };
    return async (request) => {
      try {
        return await this.#dispatch(runtime, request);
      } catch (error) {
        return this.#refusal(error);
      }
    };
  }

  #requireDefined(permission: string, what: string): void {
    if (!this.definition.permissions.some((defined) => defined.name === permission)) {
      throw new Error(`${what} needs ${permission}, which ${this.definition.id} does not define; add it to permissions.`);
    }
  }

  #webhookPath(): string {
    return this.definition.webhookPath ?? '/webhooks/studio';
  }

  async #dispatch(runtime: Runtime, request: Request): Promise<Response> {
    const { pathname } = new URL(request.url);
    if (request.method === 'GET' && pathname === '/plugin.json') {
      return json(runtime.manifest);
    }
    if (request.method === 'GET' && pathname === '/healthz') {
      return json({ status: 'ok' });
    }
    if (request.method === 'GET' && pathname === this.#module?.path && runtime.moduleSource !== undefined) {
      await this.#caller(runtime, request);
      return new Response(runtime.moduleSource, { headers: { 'content-type': 'text/javascript; charset=utf-8' } });
    }
    if (request.method === 'POST' && pathname === this.#webhookPath() && this.#subscriptions.size > 0) {
      const delivery = await this.#delivery(runtime, request);
      await this.#subscriptions.get(delivery.type)?.({ delivery, host: runtime.host });
      return new Response(null, { status: 204 });
    }
    const callback = request.method === 'POST' ? this.#callbacks.find((candidate) => candidate.path === pathname) : undefined;
    if (callback !== undefined) {
      await callback.handle({ delivery: await this.#delivery(runtime, request), host: runtime.host });
      return new Response(null, { status: 204 });
    }
    return this.#route(runtime, request, pathname);
  }

  async #route(runtime: Runtime, request: Request, pathname: string): Promise<Response> {
    for (const route of this.#routes) {
      const match = route.method === request.method ? route.pattern.exec(pathname) : null;
      if (match !== null) {
        const caller = await this.#caller(runtime, request);
        if (!caller.permissions.includes(route.permission)) {
          return problem(403, 'permission_required', `This needs the ${route.permission} permission. Ask an admin to grant it.`);
        }
        const params = Object.fromEntries(route.names.map((name, index) => [name, decodeURIComponent(match[index + 1] ?? '')]));
        return route.handle({ caller, params, request, host: runtime.host });
      }
    }
    return problem(404, 'not_found', `${this.definition.id} has no ${request.method} ${pathname}.`);
  }

  #caller(runtime: Runtime, request: Request): Promise<Caller> {
    const authorization = request.headers.get('authorization') ?? '';
    const token = authorization.startsWith('Bearer ') ? authorization.slice('Bearer '.length) : '';
    return runtime.tokens.verify(token, runtime.now());
  }

  async #delivery(runtime: Runtime, request: Request): Promise<Delivery> {
    const body = new Uint8Array(await request.arrayBuffer());
    return runtime.deliveries.verify(request.headers, body, runtime.now());
  }

  #refusal(error: unknown): Response {
    if (error instanceof RequestTokenError) {
      return problem(401, 'invalid_request_token', error.message);
    }
    if (error instanceof DeliveryError) {
      return problem(401, 'invalid_delivery', error.message);
    }
    process.stderr.write(`${this.definition.id}: ${error instanceof Error ? (error.stack ?? error.message) : String(error)}\n`);
    return problem(500, 'extension_failed', `${this.definition.name} could not answer. Try again; if it keeps failing, tell the extension's maintainer.`);
  }
}
