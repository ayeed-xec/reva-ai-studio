import { createHmac, timingSafeEqual } from 'node:crypto';

const REPLAY_WINDOW_SECONDS = 300;
const TIMESTAMP = /^-?\d+$/;
const V1_SIGNATURE = /^v1=([0-9a-f]{64})$/;

export const DELIVERY_HEADERS = {
  id: 'studio-delivery-id',
  timestamp: 'studio-delivery-timestamp',
  signature: 'studio-delivery-signature',
} as const;

export type DeliveryFailure =
  | 'missing_header'
  | 'malformed_timestamp'
  | 'timestamp_out_of_range'
  | 'bad_signature'
  | 'malformed_body'
  | 'id_mismatch';

export class DeliveryError extends Error {
  readonly reason: DeliveryFailure;

  constructor(reason: DeliveryFailure, message: string) {
    super(message);
    this.name = 'DeliveryError';
    this.reason = reason;
  }
}

export interface Delivery {
  readonly id: string;
  readonly type: string;
  readonly occurredAt: string;
  readonly data: Readonly<Record<string, unknown>>;
}

function mac(secret: string, timestamp: string, body: Uint8Array): Buffer {
  return createHmac('sha256', secret).update(`${timestamp}.`).update(body).digest();
}

export function signDelivery(secrets: readonly string[], id: string, timestamp: number, body: string): Readonly<Record<string, string>> {
  const stamp = String(timestamp);
  const encoded = Buffer.from(body);
  return {
    'content-type': 'application/json',
    [DELIVERY_HEADERS.id]: id,
    [DELIVERY_HEADERS.timestamp]: stamp,
    [DELIVERY_HEADERS.signature]: secrets.map((secret) => `v1=${mac(secret, stamp, encoded).toString('hex')}`).join(' '),
  };
}

function parseBody(body: Uint8Array): Delivery {
  let value: unknown;
  try {
    value = JSON.parse(Buffer.from(body).toString('utf8'));
  } catch {
    throw new DeliveryError('malformed_body', 'The delivery body is not JSON.');
  }
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    throw new DeliveryError('malformed_body', 'The delivery body is not a JSON object.');
  }
  const { id, type, occurred_at: occurredAt, data } = value as Readonly<Record<string, unknown>>;
  if (
    typeof id !== 'string' ||
    typeof type !== 'string' ||
    typeof occurredAt !== 'string' ||
    typeof data !== 'object' ||
    data === null ||
    Array.isArray(data)
  ) {
    throw new DeliveryError('malformed_body', 'The delivery body needs string id, type and occurred_at and an object data.');
  }
  return { id, type, occurredAt, data: data as Readonly<Record<string, unknown>> };
}

export class DeliveryVerifier {
  readonly #secrets: readonly string[];

  constructor(secrets: readonly string[]) {
    this.#secrets = secrets;
  }

  verify(headers: Headers, body: Uint8Array, now: number): Delivery {
    const id = headers.get(DELIVERY_HEADERS.id);
    const timestamp = headers.get(DELIVERY_HEADERS.timestamp);
    const signatures = headers.get(DELIVERY_HEADERS.signature);
    if (id === null || timestamp === null || signatures === null) {
      throw new DeliveryError('missing_header', 'The delivery lacks the Studio-Delivery-Id, -Timestamp or -Signature header.');
    }
    if (!TIMESTAMP.test(timestamp)) {
      throw new DeliveryError('malformed_timestamp', 'The delivery timestamp is not a whole number of seconds.');
    }
    if (Math.abs(now - Number(timestamp)) > REPLAY_WINDOW_SECONDS) {
      throw new DeliveryError('timestamp_out_of_range', 'The delivery was signed more than five minutes from now; check that the extension clock follows NTP.');
    }
    if (!this.#signedWithOurSecret(timestamp, signatures, body)) {
      throw new DeliveryError('bad_signature', 'No delivery signature matches the webhook secret; check STUDIO_WEBHOOK_SECRET.');
    }
    const delivery = parseBody(body);
    if (delivery.id !== id) {
      throw new DeliveryError('id_mismatch', 'The Studio-Delivery-Id header differs from the id in the body.');
    }
    return delivery;
  }

  #signedWithOurSecret(timestamp: string, header: string, body: Uint8Array): boolean {
    const offered = header
      .split(' ')
      .map((candidate) => V1_SIGNATURE.exec(candidate)?.[1])
      .filter((hex) => hex !== undefined)
      .map((hex) => Buffer.from(hex, 'hex'));
    const expected = this.#secrets.map((secret) => mac(secret, timestamp, body));
    return offered.some((signature) => expected.some((ours) => timingSafeEqual(signature, ours)));
  }
}
