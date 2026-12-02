import { readFile } from 'node:fs/promises';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { RemoteKeySet, RequestTokenError, RequestTokenVerifier, StaticKeySet } from '../src/tokens.ts';

interface TokenVectors {
  readonly issuer: string;
  readonly audience: string;
  readonly now: number;
  readonly jwks: { readonly keys: readonly { readonly kid: string }[] };
  readonly cases: readonly {
    readonly name: string;
    readonly token: string;
    readonly reason: string | null;
    readonly claims?: Readonly<Record<string, unknown>>;
  }[];
}

const vectors = JSON.parse(
  await readFile(new URL('../../../spec/plugin-protocol/vectors/request-tokens.json', import.meta.url), 'utf8'),
) as TokenVectors;

async function outcome(verifier: RequestTokenVerifier, token: string): Promise<string | null> {
  try {
    await verifier.verify(token, vectors.now);
    return null;
  } catch (error) {
    if (error instanceof RequestTokenError) {
      return error.reason;
    }
    throw error;
  }
}

describe('RequestTokenVerifier against the protocol vectors', () => {
  const verifier = new RequestTokenVerifier(vectors.issuer, vectors.audience, new StaticKeySet(vectors.jwks));

  it.each(vectors.cases.map((vector) => [vector.name, vector] as const))('%s', async (_, vector) => {
    expect(await outcome(verifier, vector.token)).toBe(vector.reason);
  });

  it('reads_the_caller_from_an_accepted_token', async () => {
    const accepted = vectors.cases.find((vector) => vector.reason === null);

    expect(await verifier.verify(accepted?.token ?? '', vectors.now)).toEqual({
      userId: accepted?.claims?.sub,
      persona: accepted?.claims?.persona,
      permissions: accepted?.claims?.permissions,
      requestId: accepted?.claims?.request_id,
    });
  });
});

describe('RemoteKeySet', () => {
  afterEach(() => {
    vi.unstubAllGlobals();
  });

  function countingFetch(): { readonly calls: () => number } {
    const fetch = vi.fn(() => Promise.resolve(new Response(JSON.stringify(vectors.jwks))));
    vi.stubGlobal('fetch', fetch);
    return { calls: () => fetch.mock.calls.length };
  }

  it('fetches_the_key_set_once_for_known_keys', async () => {
    const fetches = countingFetch();
    const keys = new RemoteKeySet('https://studio.example.test/.well-known/jwks.json', () => 0);
    const kid = vectors.jwks.keys[0]?.kid ?? '';

    await keys.key(kid);
    await keys.key(kid);

    expect(fetches.calls()).toBe(1);
  });

  it('refetches_for_an_unknown_key_at_most_once_every_30_seconds', async () => {
    const fetches = countingFetch();
    let now = 0;
    const keys = new RemoteKeySet('https://studio.example.test/.well-known/jwks.json', () => now);

    await keys.key('rotated-in');
    now = 29_999;
    await keys.key('rotated-in');
    expect(fetches.calls()).toBe(1);

    now = 30_000;
    await keys.key('rotated-in');
    expect(fetches.calls()).toBe(2);
  });

  it('reports_an_unreachable_key_set_as_an_unknown_key_naming_the_url', async () => {
    vi.stubGlobal('fetch', () => Promise.resolve(new Response('', { status: 503 })));
    const keys = new RemoteKeySet('https://studio.example.test/.well-known/jwks.json');

    await expect(keys.key('host-2026-12')).rejects.toMatchObject({
      reason: 'unknown_key',
      message: expect.stringContaining('https://studio.example.test/.well-known/jwks.json') as unknown,
    });
  });
});
