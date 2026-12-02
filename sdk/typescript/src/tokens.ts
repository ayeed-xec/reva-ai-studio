import { createPublicKey, verify, type KeyObject } from 'node:crypto';

export const PERSONAS = ['student', 'faculty', 'researcher', 'admin'] as const;
export type Persona = (typeof PERSONAS)[number];

const LEEWAY_SECONDS = 10;
const MAX_LIFETIME_SECONDS = 60;
const REFETCH_INTERVAL_MS = 30_000;
const SEGMENT = /^[A-Za-z0-9_-]*$/;

export type TokenFailure =
  | 'malformed'
  | 'unsupported_algorithm'
  | 'unknown_key'
  | 'bad_signature'
  | 'wrong_issuer'
  | 'wrong_audience'
  | 'invalid_claims'
  | 'lifetime_too_long'
  | 'not_yet_valid'
  | 'expired';

export class RequestTokenError extends Error {
  readonly reason: TokenFailure;

  constructor(reason: TokenFailure, message: string) {
    super(message);
    this.name = 'RequestTokenError';
    this.reason = reason;
  }
}

export interface Caller {
  readonly userId: string;
  readonly persona: Persona;
  readonly permissions: readonly string[];
  readonly requestId: string;
}

export interface KeySource {
  key(kid: string): Promise<KeyObject | undefined>;
}

type Json = Readonly<Record<string, unknown>>;

function isObject(value: unknown): value is Json {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function importKeys(document: unknown): Map<string, KeyObject> {
  const keys = isObject(document) && Array.isArray(document.keys) ? (document.keys as unknown[]) : [];
  return new Map(
    keys
      .filter(isObject)
      .filter((jwk) => jwk.kty === 'OKP' && jwk.crv === 'Ed25519' && typeof jwk.kid === 'string' && typeof jwk.x === 'string')
      .map((jwk) => [String(jwk.kid), createPublicKey({ key: { kty: 'OKP', crv: 'Ed25519', x: String(jwk.x) }, format: 'jwk' })]),
  );
}

export class StaticKeySet implements KeySource {
  readonly #keys: Map<string, KeyObject>;

  constructor(jwks: unknown) {
    this.#keys = importKeys(jwks);
  }

  key(kid: string): Promise<KeyObject | undefined> {
    return Promise.resolve(this.#keys.get(kid));
  }
}

export class RemoteKeySet implements KeySource {
  readonly #url: string;
  readonly #clock: () => number;
  #keys = new Map<string, KeyObject>();
  #fetchedAt = Number.NEGATIVE_INFINITY;
  #pending: Promise<void> | undefined;

  constructor(url: string, clock: () => number = Date.now) {
    this.#url = url;
    this.#clock = clock;
  }

  async key(kid: string): Promise<KeyObject | undefined> {
    if (!this.#keys.has(kid) && this.#clock() - this.#fetchedAt >= REFETCH_INTERVAL_MS) {
      this.#pending ??= this.#refresh().finally(() => {
        this.#pending = undefined;
      });
      await this.#pending;
    }
    return this.#keys.get(kid);
  }

  async #refresh(): Promise<void> {
    this.#fetchedAt = this.#clock();
    const response = await fetch(this.#url, { signal: AbortSignal.timeout(5000) }).catch((error: unknown) => {
      throw new RequestTokenError('unknown_key', `The host key set at ${this.#url} could not be fetched (${String(error)}); check STUDIO_HOST_URL.`);
    });
    if (!response.ok) {
      throw new RequestTokenError('unknown_key', `The host key set at ${this.#url} answered ${String(response.status)}; check STUDIO_HOST_URL.`);
    }
    this.#keys = importKeys(await response.json());
  }
}

function decode(segment: string): Json {
  if (segment === '' || !SEGMENT.test(segment)) {
    throw new RequestTokenError('malformed', 'The request token is not three base64url segments.');
  }
  let value: unknown;
  try {
    value = JSON.parse(Buffer.from(segment, 'base64url').toString('utf8'));
  } catch {
    throw new RequestTokenError('malformed', 'The request token header or claims are not JSON.');
  }
  if (!isObject(value)) {
    throw new RequestTokenError('malformed', 'The request token header or claims are not JSON objects.');
  }
  return value;
}

function isPersona(value: unknown): value is Persona {
  return PERSONAS.some((persona) => persona === value);
}

function signatureMatches(signingInput: string, signature: string, key: KeyObject): boolean {
  try {
    return SEGMENT.test(signature) && verify(null, Buffer.from(signingInput), key, Buffer.from(signature, 'base64url'));
  } catch {
    return false;
  }
}

interface Lifetime {
  readonly issuedAt: number;
  readonly expiresAt: number;
}

function claimedCaller(claims: Json): Caller & Lifetime {
  const { sub, persona, permissions, request_id: requestId, iat, exp } = claims;
  if (
    typeof iat !== 'number' ||
    typeof exp !== 'number' ||
    !Number.isInteger(iat) ||
    !Number.isInteger(exp) ||
    typeof sub !== 'string' ||
    sub === '' ||
    typeof requestId !== 'string' ||
    requestId === '' ||
    !isPersona(persona) ||
    !Array.isArray(permissions) ||
    !permissions.every((permission) => typeof permission === 'string')
  ) {
    throw new RequestTokenError('invalid_claims', 'The request token lacks sub, persona, permissions, request_id, iat or exp in the protocol v1 form.');
  }
  return { userId: sub, persona, permissions, requestId, issuedAt: iat, expiresAt: exp };
}

export class RequestTokenVerifier {
  readonly #issuer: string;
  readonly #audience: string;
  readonly #keys: KeySource;

  constructor(issuer: string, audience: string, keys: KeySource) {
    this.#issuer = issuer;
    this.#audience = audience;
    this.#keys = keys;
  }

  async verify(token: string, now: number): Promise<Caller> {
    const segments = token.split('.');
    if (segments.length !== 3) {
      throw new RequestTokenError('malformed', 'The request token is not three base64url segments.');
    }
    const [encodedHeader = '', encodedClaims = '', signature = ''] = segments;
    const header = decode(encodedHeader);
    const claims = decode(encodedClaims);
    if (header.alg !== 'EdDSA') {
      throw new RequestTokenError('unsupported_algorithm', `The request token is signed with ${String(header.alg)}; only EdDSA is accepted.`);
    }
    if (typeof header.kid !== 'string' || header.kid === '') {
      throw new RequestTokenError('malformed', 'The request token does not name its signing key.');
    }
    const key = await this.#keys.key(header.kid);
    if (key === undefined) {
      throw new RequestTokenError('unknown_key', `The request token is signed with key ${header.kid}, which the host does not publish.`);
    }
    if (!signatureMatches(`${encodedHeader}.${encodedClaims}`, signature, key)) {
      throw new RequestTokenError('bad_signature', "The request token's signature does not match the host key.");
    }
    return this.#checkClaims(claims, now);
  }

  #checkClaims(claims: Json, now: number): Caller {
    if (claims.iss !== this.#issuer) {
      throw new RequestTokenError('wrong_issuer', `The request token was issued by ${String(claims.iss)}, not ${this.#issuer}; check STUDIO_HOST_URL.`);
    }
    if (claims.aud !== this.#audience) {
      throw new RequestTokenError('wrong_audience', `The request token is for ${JSON.stringify(claims.aud)}, not ${this.#audience}.`);
    }
    const { issuedAt, expiresAt, ...caller } = claimedCaller(claims);
    const lifetime = expiresAt - issuedAt;
    if (lifetime < 1 || lifetime > MAX_LIFETIME_SECONDS) {
      throw new RequestTokenError('lifetime_too_long', `The request token lives ${String(lifetime)} seconds; the limit is 60.`);
    }
    if (issuedAt > now + LEEWAY_SECONDS) {
      throw new RequestTokenError('not_yet_valid', 'The request token was issued in the future; check that the extension clock follows NTP.');
    }
    if (expiresAt < now - LEEWAY_SECONDS) {
      throw new RequestTokenError('expired', 'The request token has expired. Retry the request.');
    }
    return caller;
  }
}
