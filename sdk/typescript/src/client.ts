import type { KeySet, Persona } from "./token.js";

const API = "/api/extensions/v1";

export interface Entry {
  key: string;
  value: unknown;
  updated_at: string;
}

export interface User {
  id: string;
  display_name: string;
  email: string;
  persona: Persona;
}

export interface Health {
  status: "ok";
  protocol: "v1";
  installation_id: string;
}

export class HostError extends Error {
  readonly status: number;
  readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.status = status;
    this.code = code;
  }
}

export class HostClient {
  readonly hostUrl: string;
  private readonly token: string;
  private readonly timeoutMs: number;

  constructor(hostUrl: string, installationToken: string, timeoutMs = 10_000) {
    this.hostUrl = hostUrl.replace(/\/+$/, "");
    this.token = installationToken;
    this.timeoutMs = timeoutMs;
  }

  async getValue(key: string): Promise<Entry | undefined> {
    try {
      return await this.call<Entry>("GET", `${API}/kv/${encodeURIComponent(key)}`);
    } catch (error) {
      if (error instanceof HostError && error.status === 404) {
        return undefined;
      }
      throw error;
    }
  }

  putValue(key: string, value: unknown): Promise<Entry> {
    return this.call<Entry>("PUT", `${API}/kv/${encodeURIComponent(key)}`, { value });
  }

  async deleteValue(key: string): Promise<void> {
    await this.call<undefined>("DELETE", `${API}/kv/${encodeURIComponent(key)}`);
  }

  async publishEvent(type: string, data: Record<string, unknown>): Promise<string> {
    return (await this.call<{ id: string }>("POST", `${API}/events`, { type, data })).id;
  }

  getUser(userId: string): Promise<User> {
    return this.call<User>("GET", `${API}/users/${encodeURIComponent(userId)}`);
  }

  getHealth(): Promise<Health> {
    return this.call<Health>("GET", `${API}/health`);
  }

  getSigningKeys(): Promise<KeySet> {
    return this.call<KeySet>("GET", "/.well-known/jwks.json");
  }

  private async call<T>(method: string, path: string, body?: unknown): Promise<T> {
    const response = await fetch(this.hostUrl + path, {
      method,
      headers: { authorization: `Bearer ${this.token}`, "content-type": "application/json" },
      body: body === undefined ? undefined : JSON.stringify(body),
      signal: AbortSignal.timeout(this.timeoutMs),
    });
    const text = await response.text();
    if (!response.ok) {
      throw hostError(response.status, text);
    }
    return (text === "" ? undefined : JSON.parse(text)) as T;
  }
}

function hostError(status: number, text: string): HostError {
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    parsed = undefined;
  }
  const { code, message } = (parsed ?? {}) as { code?: unknown; message?: unknown };
  return typeof code === "string" && typeof message === "string"
    ? new HostError(status, code, message)
    : new HostError(status, "unexpected_answer", text.slice(0, 200));
}
