import { readFile } from 'node:fs/promises';
import { describe, expect, it } from 'vitest';
import { DeliveryError, DeliveryVerifier } from '../src/deliveries.ts';

interface DeliveryCase {
  readonly name: string;
  readonly headers: Readonly<Record<string, string>>;
  readonly body: string;
  readonly reason: string | null;
}

interface DeliveryVectors {
  readonly secrets: readonly string[];
  readonly now: number;
  readonly cases: readonly DeliveryCase[];
}

const vectors = JSON.parse(
  await readFile(new URL('../../../spec/plugin-protocol/vectors/deliveries.json', import.meta.url), 'utf8'),
) as DeliveryVectors;

function outcome(verifier: DeliveryVerifier, vector: DeliveryCase): string | null {
  try {
    verifier.verify(new Headers(vector.headers), new TextEncoder().encode(vector.body), vectors.now);
    return null;
  } catch (error) {
    if (error instanceof DeliveryError) {
      return error.reason;
    }
    throw error;
  }
}

describe('DeliveryVerifier against the protocol vectors', () => {
  const verifier = new DeliveryVerifier(vectors.secrets);

  it.each(vectors.cases.map((vector) => [vector.name, vector] as const))('%s', (_, vector) => {
    expect(outcome(verifier, vector)).toBe(vector.reason);
  });

  it('reads_the_event_from_an_accepted_delivery', () => {
    const accepted = vectors.cases.find((vector) => vector.reason === null);
    const delivery = verifier.verify(new Headers(accepted?.headers), new TextEncoder().encode(accepted?.body), vectors.now);

    expect(delivery).toMatchObject({ type: 'labs.lab_published', data: { version: 3, title: 'Attention from scratch' } });
  });
});
