import { createHmac, randomUUID } from 'node:crypto';

export const REPLAY_WINDOW_SECONDS = 300;

export interface DeliveryBody {
  readonly id: string;
  readonly type: string;
  readonly occurred_at: string;
  readonly data: Readonly<Record<string, unknown>>;
}

export interface SignedDelivery {
  readonly headers: Readonly<Record<string, string>>;
  readonly body: string;
}

export function deliveryBody(type: string, data: Readonly<Record<string, unknown>>, occurredAt: Date): DeliveryBody {
  return { id: randomUUID(), type, occurred_at: occurredAt.toISOString().replace(/\.\d{3}Z$/, 'Z'), data };
}

export function signature(secret: string, timestamp: string, body: string): string {
  return `v1=${createHmac('sha256', secret).update(`${timestamp}.${body}`).digest('hex')}`;
}

export function signDelivery(
  secrets: readonly string[],
  id: string,
  timestamp: number,
  body: string,
): SignedDelivery {
  const stamp = String(timestamp);
  return {
    headers: {
      'content-type': 'application/json',
      'studio-delivery-id': id,
      'studio-delivery-timestamp': stamp,
      'studio-delivery-signature': secrets.map((secret) => signature(secret, stamp, body)).join(' '),
    },
    body,
  };
}
