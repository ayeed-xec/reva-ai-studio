import { generateKeyPairSync, randomBytes, randomUUID } from "node:crypto";
import { createServer, type IncomingHttpHeaders, type Server } from "node:http";
import type { AddressInfo } from "node:net";

import type { Entry, User } from "./client.js";
import { Reply } from "./extension.js";
import { type Manifest, pathPattern } from "./manifest.js";
import { type Persona, publicJwk, signRequestToken } from "./token.js";
import { SIGNATURE_HEADER, TIMESTAMP_HEADER, webhookSignature } from "./webhook.js";

const KID = "fake-host";
const API = "/api/extensions/v1";
const VALUE_LIMIT = 64 * 1024;
const KEY = /^[A-Za-z0-9._:-]{1,200}$/;
const EVENT_TYPE = /^[a-z][a-z0-9]*\.[a-z][a-z0-9_]*$/;

export interface PublishedEvent {
  id: string;
  type: string;
  data: Record<string, unknown>;
}

const nowSeconds = () => Math.floor(Date.now() / 1000);
const rfc3339 = () => new Date().toISOString().replace(/\.\d{3}Z$/, "Z");

export class FakeHost {
  readonly manifest: Manifest;
  baseUrl: string;
  webhookSecret = randomBytes(32).toString("base64url");
  readonly installationId = randomUUID();
  readonly installationToken = randomBytes(32).toString("base64url");
  readonly user: User;
  readonly store = new Map<string, Entry>();
  readonly published: PublishedEvent[] = [];
  private readonly approved: ReadonlySet<string>;
  private readonly keys = generateKeyPairSync("ed25519");
  private readonly server: Server;

  constructor(manifest: Manifest, persona: Persona = "student") {
    this.manifest = manifest;
    this.baseUrl = manifest.base_url;
    this.approved = new Set(manifest.permissions);
    this.user = { id: randomUUID(), display_name: "Asha Rao", email: "asha.rao@example.edu", persona };
    this.server = createServer((request, response) => {
      const chunks: Buffer[] = [];
      request.on("data", (chunk: Buffer) => chunks.push(chunk));
      request.on("end", () => {
        void this.handle(request.method ?? "GET", request.url ?? "/", request.headers, Buffer.concat(chunks)).then((reply) => {
          response.writeHead(reply.status, { "content-type": reply.contentType });
          response.end(reply.body);
        });
      });
    });
  }

  get url(): string {
    return `http://127.0.0.1:${(this.server.address() as AddressInfo).port}`;
  }

  environment(): Record<string, string> {
    return {
      STUDIO_HOST_URL: this.url,
      STUDIO_INSTALLATION_TOKEN: this.installationToken,
      STUDIO_WEBHOOK_SECRET: this.webhookSecret,
    };
  }

  start(port = 8790): Promise<this> {
    return new Promise((resolve, reject) => {
      this.server.once("error", reject);
      this.server.listen(port, "127.0.0.1", () => {
        resolve(this);
      });
    });
  }

  stop(): Promise<void> {
    return new Promise((resolve) => {
      this.server.close(() => {
        resolve();
      });
      this.server.closeAllConnections();
    });
  }

  requestToken(now = nowSeconds()): string {
    return signRequestToken(this.keys.privateKey, KID, {
      iss: this.url,
      aud: this.manifest.id,
      sub: this.user.id,
      installation_id: this.installationId,
      persona: this.user.persona,
      permissions: [...this.approved].sort(),
      jti: randomUUID(),
      iat: now,
      exp: now + 60,
    });
  }

  deliver(eventType: string, data: Record<string, unknown>): Promise<number> {
    const subscription = (this.manifest.events ?? []).find((event) => event.event === eventType);
    if (subscription === undefined) {
      throw new Error(`${this.manifest.id} does not subscribe to ${eventType}.`);
    }
    return this.postSigned(subscription.path, eventType, data);
  }

  trigger(scheduleName: string): Promise<number> {
    const schedule = (this.manifest.schedules ?? []).find((entry) => entry.name === scheduleName);
    if (schedule === undefined) {
      throw new Error(`${this.manifest.id} has no schedule named ${scheduleName}.`);
    }
    return this.postSigned(schedule.path, `schedule.${scheduleName}`, { scheduled_for: rfc3339() });
  }

  async handle(method: string, target: string, headers: IncomingHttpHeaders, body: Buffer): Promise<Reply> {
    const url = new URL(target, "http://fake-host");
    const path = url.pathname;
    if (method === "GET" && path === "/.well-known/jwks.json") {
      return Reply.json(200, { keys: [publicJwk(this.keys.publicKey, KID)] });
    }
    if (path.startsWith(`${API}/`)) {
      if (headers.authorization !== `Bearer ${this.installationToken}`) {
        return Reply.problem(401, "invalid_installation_token", "Send the installation token the fake host printed.");
      }
      return this.api(method, path.slice(API.length), body);
    }
    const prefix = `/api/ext/${this.manifest.id}`;
    if (path.startsWith(`${prefix}/`)) {
      return this.proxy(method, path.slice(prefix.length), url.search, headers, body);
    }
    if (method === "POST" && path.startsWith("/fake/events/")) {
      return this.fakeDelivery(() => this.deliver(path.slice("/fake/events/".length), parseObject(body)));
    }
    if (method === "POST" && path.startsWith("/fake/schedules/")) {
      return this.fakeDelivery(() => this.trigger(path.slice("/fake/schedules/".length)));
    }
    if (method === "GET" && path === "/fake/events") {
      return Reply.json(200, this.published);
    }
    return Reply.problem(404, "not_found", `The fake host has no ${method} ${path}.`);
  }

  private async fakeDelivery(send: () => Promise<number>): Promise<Reply> {
    try {
      return Reply.json(200, { extension_status: await send() });
    } catch (error) {
      return Reply.problem(404, "not_subscribed", error instanceof Error ? error.message : String(error));
    }
  }

  private async postSigned(path: string, type: string, data: Record<string, unknown>): Promise<number> {
    const envelope = { id: randomUUID(), type, occurred_at: rfc3339(), installation_id: this.installationId, data };
    const body = Buffer.from(JSON.stringify(envelope));
    const timestamp = nowSeconds();
    const headers = {
      "content-type": "application/json",
      [TIMESTAMP_HEADER]: String(timestamp),
      [SIGNATURE_HEADER]: webhookSignature(this.webhookSecret, timestamp, body),
    };
    return (await this.send("POST", path, "", headers, body)).status;
  }

  private async send(method: string, path: string, search: string, headers: Record<string, string>, body: Buffer): Promise<Reply> {
    try {
      const response = await fetch(`${this.baseUrl}${path}${search}`, {
        method,
        headers,
        body: method === "GET" || method === "DELETE" ? null : new Uint8Array(body),
        signal: AbortSignal.timeout(30_000),
      });
      const contentType = response.headers.get("content-type") ?? "application/octet-stream";
      return new Reply(response.status, Buffer.from(await response.arrayBuffer()), contentType);
    } catch {
      return Reply.problem(503, "extension_unavailable", "This extension is not responding. Start it, then try again.");
    }
  }

  private proxy(method: string, rest: string, search: string, headers: IncomingHttpHeaders, body: Buffer): Promise<Reply> | Reply {
    const pages = (this.manifest.pages ?? []).map((page) => ({ method: "GET", ...page }));
    const declared = [...(this.manifest.routes ?? []), ...pages];
    const match = declared.find((route) => route.method === method && pathPattern(route.path).test(rest));
    if (match === undefined) {
      return Reply.problem(404, "not_found", `${this.manifest.id} declares no ${method} ${rest}.`);
    }
    if (!this.approved.has(match.permission)) {
      return Reply.problem(403, "permission_required", `This needs the ${match.permission} permission.`);
    }
    const forwarded: Record<string, string> = { authorization: `Bearer ${this.requestToken()}` };
    if (headers["content-type"] !== undefined) {
      forwarded["content-type"] = headers["content-type"];
    }
    return this.send(method, rest, search, forwarded, body);
  }

  private api(method: string, path: string, body: Buffer): Reply {
    if (path.startsWith("/kv/")) {
      return this.keyValue(method, decodeURIComponent(path.slice("/kv/".length)), body);
    }
    if (method === "POST" && path === "/events") {
      return this.publish(body);
    }
    if (method === "GET" && path.startsWith("/users/")) {
      if (!this.approved.has("people.list_users")) {
        return Reply.problem(403, "permission_not_approved", "Request people.list_users in plugin.json to look up people.");
      }
      return path.slice("/users/".length) === this.user.id
        ? Reply.json(200, this.user)
        : Reply.problem(404, "user_not_found", "No person has that id.");
    }
    if (method === "GET" && path === "/health") {
      return Reply.json(200, { status: "ok", protocol: "v1", installation_id: this.installationId });
    }
    return Reply.problem(404, "not_found", `The host API has no ${method} ${path}.`);
  }

  private keyValue(method: string, key: string, body: Buffer): Reply {
    if (!KEY.test(key)) {
      return Reply.problem(400, "invalid_key", "Keys are 1 to 200 letters, digits, dots, underscores, colons or hyphens.");
    }
    if (method === "GET") {
      const entry = this.store.get(key);
      return entry === undefined ? Reply.problem(404, "key_not_found", `Nothing is stored under ${key}.`) : Reply.json(200, entry);
    }
    if (method === "DELETE") {
      this.store.delete(key);
      return new Reply(204, "");
    }
    if (method === "PUT") {
      const request = parseObject(body);
      if (!("value" in request)) {
        return Reply.problem(400, "invalid_body", 'Send {"value": ...}.');
      }
      if (Buffer.byteLength(JSON.stringify(request["value"])) > VALUE_LIMIT) {
        return Reply.problem(413, "value_too_large", "Values are limited to 64 KiB.");
      }
      const entry = { key, value: request["value"], updated_at: rfc3339() };
      this.store.set(key, entry);
      return Reply.json(200, entry);
    }
    return Reply.problem(404, "not_found", `The key-value store has no ${method}.`);
  }

  private publish(body: Buffer): Reply {
    const { type, data } = parseObject(body);
    if (typeof type !== "string" || !EVENT_TYPE.test(type) || typeof data !== "object" || data === null || Array.isArray(data)) {
      return Reply.problem(400, "invalid_event", 'Send {"type": "<id>.<name>", "data": {...}}.');
    }
    if (!type.startsWith(`${this.manifest.id}.`)) {
      return Reply.problem(403, "event_outside_namespace", `Event types must start with ${this.manifest.id}.`);
    }
    const event = { id: randomUUID(), type, data: data as Record<string, unknown> };
    this.published.push(event);
    console.log(`Published ${type}: ${JSON.stringify(event.data)}`);
    return Reply.json(202, { id: event.id });
  }
}

function parseObject(body: Buffer): Record<string, unknown> {
  try {
    const value: unknown = JSON.parse(body.length === 0 ? "{}" : body.toString("utf8"));
    return typeof value === "object" && value !== null && !Array.isArray(value) ? (value as Record<string, unknown>) : {};
  } catch {
    return {};
  }
}
