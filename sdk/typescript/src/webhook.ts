import { createHmac, timingSafeEqual } from "node:crypto";

export const TOLERANCE_SECONDS = 300;
export const TIMESTAMP_HEADER = "Studio-Webhook-Timestamp";
export const SIGNATURE_HEADER = "Studio-Webhook-Signature";

const SIGNATURE_ENTRY = /^v1=[0-9a-f]{64}$/;
const DIGITS = /^[0-9]+$/;

export type WebhookRejection =
  | "missing_header"
  | "malformed_header"
  | "timestamp_outside_tolerance"
  | "bad_signature"
  | "malformed_body"
  | "replayed";

export class WebhookRejected extends Error {
  readonly code: WebhookRejection;

  constructor(code: WebhookRejection) {
    super(`The webhook was rejected: ${code}.`);
    this.code = code;
  }
}

export interface Delivery {
  id: string;
  type: string;
  occurredAt: string;
  installationId: string;
  data: Record<string, unknown>;
  timestamp: number;
}

export type Headers = Record<string, string | string[] | undefined>;

export function webhookSignature(secret: string, timestamp: number, body: Uint8Array): string {
  const mac = createHmac("sha256", secret).update(`${timestamp}.`).update(body);
  return `v1=${mac.digest("hex")}`;
}

function header(headers: Headers, name: string): string | undefined {
  const wanted = name.toLowerCase();
  const found = Object.entries(headers).find(([key]) => key.toLowerCase() === wanted)?.[1];
  return Array.isArray(found) ? found.join(",") : found;
}

export class WebhookReceiver {
  private readonly secret: string;
  private handled = new Map<string, number>();

  constructor(secret: string) {
    this.secret = secret;
  }

  verify(headers: Headers, body: Uint8Array, now: number): Delivery {
    const timestampText = header(headers, TIMESTAMP_HEADER);
    const signatureText = header(headers, SIGNATURE_HEADER);
    if (timestampText === undefined || signatureText === undefined) {
      throw new WebhookRejected("missing_header");
    }
    const candidates = signatureText
      .split(",")
      .map((entry) => entry.trim())
      .filter((entry) => SIGNATURE_ENTRY.test(entry));
    if (!DIGITS.test(timestampText) || candidates.length === 0) {
      throw new WebhookRejected("malformed_header");
    }
    const timestamp = Number(timestampText);
    if (Math.abs(now - timestamp) > TOLERANCE_SECONDS) {
      throw new WebhookRejected("timestamp_outside_tolerance");
    }
    const expected = Buffer.from(webhookSignature(this.secret, timestamp, body));
    if (!candidates.some((candidate) => timingSafeEqual(expected, Buffer.from(candidate)))) {
      throw new WebhookRejected("bad_signature");
    }
    const delivery = parseEnvelope(body, timestamp);
    this.handled = new Map([...this.handled].filter(([, expiry]) => expiry >= now));
    if (this.handled.has(delivery.id)) {
      throw new WebhookRejected("replayed");
    }
    this.handled.set(delivery.id, timestamp + TOLERANCE_SECONDS);
    return delivery;
  }

  release(delivery: Delivery): void {
    this.handled.delete(delivery.id);
  }

  markHandled(delivery: Delivery): void {
    this.handled.set(delivery.id, delivery.timestamp + TOLERANCE_SECONDS);
  }
}

function parseEnvelope(body: Uint8Array, timestamp: number): Delivery {
  let envelope: unknown;
  try {
    envelope = JSON.parse(Buffer.from(body).toString("utf8"));
  } catch {
    throw new WebhookRejected("malformed_body");
  }
  if (typeof envelope !== "object" || envelope === null || Array.isArray(envelope)) {
    throw new WebhookRejected("malformed_body");
  }
  const { id, type, occurred_at, installation_id, data } = envelope as Record<string, unknown>;
  const strings = [id, type, occurred_at, installation_id].every((value) => typeof value === "string");
  if (!strings || typeof data !== "object" || data === null || Array.isArray(data)) {
    throw new WebhookRejected("malformed_body");
  }
  return {
    id: id as string,
    type: type as string,
    occurredAt: occurred_at as string,
    installationId: installation_id as string,
    data: data as Record<string, unknown>,
    timestamp,
  };
}
