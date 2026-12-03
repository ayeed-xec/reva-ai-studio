import { readFileSync } from "node:fs";
import { createServer, type IncomingMessage, type Server, type ServerResponse } from "node:http";

import { HostClient } from "./client.js";
import { type Manifest, pathPattern } from "./manifest.js";
import { type RequestContext, SeenTokens, TokenRejected, TokenVerifier } from "./token.js";
import { type Delivery, WebhookReceiver, WebhookRejected } from "./webhook.js";

const KEY_REFRESH_MS = 60_000;

export interface Request {
  method: string;
  path: string;
  params: Record<string, string>;
  query: URLSearchParams;
  body: Buffer;
  context: RequestContext;
}

export class Reply {
  readonly status: number;
  readonly body: Buffer;
  readonly contentType: string;

  constructor(status: number, body: string | Buffer, contentType = "application/json") {
    this.status = status;
    this.body = Buffer.from(body);
    this.contentType = contentType;
  }

  static json(status: number, value: unknown): Reply {
    return new Reply(status, JSON.stringify(value));
  }

  static problem(status: number, code: string, message: string): Reply {
    return Reply.json(status, { code, message });
  }
}

export type RouteHandler = (request: Request) => unknown;
export type DeliveryHandler = (delivery: Delivery) => unknown;

interface Route {
  method: string;
  pattern: RegExp;
  permission: string;
  handler: RouteHandler;
}

export class Extension {
  readonly manifest: Manifest;
  readonly host: HostClient;
  private readonly receiver: WebhookReceiver;
  private readonly seen = new SeenTokens();
  private readonly routes: Route[] = [];
  private readonly deliveries = new Map<string, Map<string, DeliveryHandler>>();
  private verifier: Promise<TokenVerifier> | undefined;
  private keysFetchedAt = 0;

  constructor(manifest: Manifest, host: HostClient, webhookSecret: string) {
    this.manifest = manifest;
    this.host = host;
    this.receiver = new WebhookReceiver(webhookSecret);
  }

  static fromEnvironment(manifestPath: string | URL): Extension {
    const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as Manifest;
    const names = ["STUDIO_HOST_URL", "STUDIO_INSTALLATION_TOKEN", "STUDIO_WEBHOOK_SECRET"] as const;
    const missing = names.filter((name) => !process.env[name]);
    if (missing.length > 0) {
      throw new Error(
        `Set ${missing.join(", ")} before starting ${manifest.id}. The fake host prints them, and the admin console shows them when an installation is approved.`,
      );
    }
    const host = new HostClient(process.env["STUDIO_HOST_URL"] ?? "", process.env["STUDIO_INSTALLATION_TOKEN"] ?? "");
    return new Extension(manifest, host, process.env["STUDIO_WEBHOOK_SECRET"] ?? "");
  }

  route(method: string, path: string, handler: RouteHandler): this {
    const declared = (this.manifest.routes ?? []).find((route) => route.method === method && route.path === path);
    if (declared === undefined) {
      throw new Error(`${method} ${path} is not a route in the manifest; add it to routes in plugin.json first.`);
    }
    this.routes.push({ method, pattern: pathPattern(path), permission: declared.permission, handler });
    return this;
  }

  page(path: string, handler: RouteHandler): this {
    const declared = (this.manifest.pages ?? []).find((page) => page.path === path);
    if (declared === undefined) {
      throw new Error(`${path} is not a page in the manifest; add it to pages in plugin.json first.`);
    }
    this.routes.push({ method: "GET", pattern: pathPattern(path), permission: declared.permission, handler });
    return this;
  }

  event(name: string, handler: DeliveryHandler): this {
    const declared = (this.manifest.events ?? []).find((event) => event.event === name);
    if (declared === undefined) {
      throw new Error(`${name} is not subscribed in the manifest; add it to events in plugin.json first.`);
    }
    return this.onDelivery(declared.path, name, handler);
  }

  schedule(name: string, handler: DeliveryHandler): this {
    const declared = (this.manifest.schedules ?? []).find((schedule) => schedule.name === name);
    if (declared === undefined) {
      throw new Error(`${name} is not a schedule in the manifest; add it to schedules in plugin.json first.`);
    }
    return this.onDelivery(declared.path, `schedule.${name}`, handler);
  }

  listen(port = Number(new URL(this.manifest.base_url).port || 80)): Promise<Server> {
    const server = createServer((request, response) => {
      void this.handle(request, response);
    });
    return new Promise((resolve) => {
      server.listen(port, "127.0.0.1", () => {
        resolve(server);
      });
    });
  }

  async handle(request: IncomingMessage, response: ServerResponse): Promise<void> {
    const chunks: Buffer[] = [];
    for await (const chunk of request) {
      chunks.push(chunk as Buffer);
    }
    const url = new URL(request.url ?? "/", "http://extension");
    let reply: Reply;
    try {
      reply = await this.respond(request.method ?? "GET", url, request.headers, Buffer.concat(chunks));
    } catch (error) {
      console.error(error);
      reply = Reply.problem(500, "extension_failed", `${this.manifest.name} could not finish this request.`);
    }
    response.writeHead(reply.status, { "content-type": reply.contentType });
    response.end(reply.body);
  }

  async respond(method: string, url: URL, headers: IncomingMessage["headers"], body: Buffer): Promise<Reply> {
    if (method === "GET" && url.pathname === "/healthz") {
      return Reply.json(200, { status: "ok" });
    }
    if (method === "GET" && url.pathname === "/plugin.json") {
      return Reply.json(200, this.manifest);
    }
    const handlers = this.deliveries.get(url.pathname);
    if (method === "POST" && handlers !== undefined) {
      return this.receive(handlers, url.pathname, headers, body);
    }
    for (const route of this.routes) {
      const match = route.method === method ? route.pattern.exec(url.pathname) : null;
      if (match !== null) {
        return this.dispatch(route, match.groups ?? {}, method, url, headers, body);
      }
    }
    return Reply.problem(404, "not_found", `${this.manifest.id} has no ${method} ${url.pathname}.`);
  }

  private onDelivery(path: string, type: string, handler: DeliveryHandler): this {
    const handlers = this.deliveries.get(path) ?? new Map<string, DeliveryHandler>();
    handlers.set(type, handler);
    this.deliveries.set(path, handlers);
    return this;
  }

  private async dispatch(
    route: Route,
    params: Record<string, string>,
    method: string,
    url: URL,
    headers: IncomingMessage["headers"],
    body: Buffer,
  ): Promise<Reply> {
    let context: RequestContext;
    try {
      context = await this.verify((headers.authorization ?? "").replace(/^Bearer /, "").trim());
      this.seen.claim(context, Math.floor(Date.now() / 1000));
    } catch (error) {
      if (error instanceof TokenRejected) {
        return Reply.problem(401, "invalid_request_token", `The request token was refused (${error.code}). Send the request through the host.`);
      }
      throw error;
    }
    if (!context.permissions.has(route.permission)) {
      return Reply.problem(403, "permission_required", `This needs the ${route.permission} permission.`);
    }
    return asReply(await route.handler({ method, path: url.pathname, params, query: url.searchParams, body, context }));
  }

  private async receive(
    handlers: Map<string, DeliveryHandler>,
    path: string,
    headers: IncomingMessage["headers"],
    body: Buffer,
  ): Promise<Reply> {
    let delivery: Delivery;
    try {
      delivery = this.receiver.verify(headers, body, Math.floor(Date.now() / 1000));
    } catch (error) {
      if (!(error instanceof WebhookRejected)) {
        throw error;
      }
      if (error.code === "replayed") {
        return Reply.json(200, { received: "already handled" });
      }
      return error.code === "malformed_body"
        ? Reply.problem(400, "malformed_body", "The delivery is not an event envelope.")
        : Reply.problem(401, "invalid_webhook_signature", `The delivery was refused (${error.code}).`);
    }
    const handler = handlers.get(delivery.type);
    if (handler === undefined) {
      this.receiver.release(delivery);
      return Reply.problem(404, "not_subscribed", `${path} does not handle ${delivery.type}.`);
    }
    try {
      await handler(delivery);
    } catch (error) {
      this.receiver.release(delivery);
      throw error;
    }
    this.receiver.markHandled(delivery);
    return Reply.json(200, { received: delivery.id });
  }

  private async verify(token: string): Promise<RequestContext> {
    const now = Math.floor(Date.now() / 1000);
    try {
      return (await this.currentVerifier(false)).verify(token, now);
    } catch (error) {
      const recent = Date.now() - this.keysFetchedAt < KEY_REFRESH_MS;
      if (!(error instanceof TokenRejected) || error.code !== "unknown_key" || recent) {
        throw error;
      }
    }
    return (await this.currentVerifier(true)).verify(token, now);
  }

  private currentVerifier(refresh: boolean): Promise<TokenVerifier> {
    if (this.verifier === undefined || refresh) {
      this.keysFetchedAt = Date.now();
      this.verifier = this.host.getSigningKeys().then(
        (jwks) => new TokenVerifier(this.host.hostUrl, this.manifest.id, this.manifest.permissions, jwks),
        () => {
          this.verifier = undefined;
          throw new TokenRejected("unknown_key");
        },
      );
    }
    return this.verifier;
  }
}

function asReply(result: unknown): Reply {
  if (result instanceof Reply) {
    return result;
  }
  if (typeof result === "string") {
    return new Reply(200, result, "text/html; charset=utf-8");
  }
  return Reply.json(200, result);
}
