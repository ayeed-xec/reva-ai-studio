import { createPublicKey, sign, verify, type KeyObject } from "node:crypto";

export const LEEWAY_SECONDS = 5;
export const MAX_LIFETIME_SECONDS = 60;

const PERSONAS = ["student", "faculty", "researcher", "admin"] as const;
const SEGMENT = /^[A-Za-z0-9_-]+$/;

export type Persona = (typeof PERSONAS)[number];

export type TokenRejection =
  | "malformed"
  | "unsupported_algorithm"
  | "unknown_key"
  | "bad_signature"
  | "wrong_issuer"
  | "wrong_audience"
  | "expired"
  | "not_yet_valid"
  | "lifetime_too_long"
  | "permission_not_approved"
  | "replayed";

export class TokenRejected extends Error {
  readonly code: TokenRejection;

  constructor(code: TokenRejection) {
    super(`The request token was rejected: ${code}.`);
    this.code = code;
  }
}

export interface RequestContext {
  userId: string;
  installationId: string;
  persona: Persona;
  permissions: ReadonlySet<string>;
  requestId: string;
  expiresAt: number;
}

export class SeenTokens {
  private seen = new Map<string, number>();

  claim(context: RequestContext, now: number): void {
    this.seen = new Map([...this.seen].filter(([, expiry]) => expiry >= now));
    if (this.seen.has(context.requestId)) {
      throw new TokenRejected("replayed");
    }
    this.seen.set(context.requestId, context.expiresAt + LEEWAY_SECONDS);
  }
}

export interface Jwk {
  kty: string;
  crv: string;
  x: string;
  kid: string;
  alg: string;
  use: string;
}

export interface KeySet {
  keys: Jwk[];
}

export interface RequestClaims {
  iss: string;
  aud: string;
  sub: string;
  installation_id: string;
  persona: Persona;
  permissions: string[];
  jti: string;
  iat: number;
  exp: number;
}

export class TokenVerifier {
  readonly issuer: string;
  readonly audience: string;
  private readonly approved: ReadonlySet<string>;
  private readonly keys: Map<string, KeyObject>;

  constructor(issuer: string, audience: string, approvedPermissions: Iterable<string>, jwks: KeySet) {
    this.issuer = issuer;
    this.audience = audience;
    this.approved = new Set(approvedPermissions);
    this.keys = new Map(
      jwks.keys
        .filter((key) => key.kty === "OKP" && key.crv === "Ed25519")
        .map((key) => [key.kid, createPublicKey({ key: { kty: key.kty, crv: key.crv, x: key.x }, format: "jwk" })]),
    );
  }

  verify(token: string, now: number): RequestContext {
    const segments = token.split(".");
    const [header, payload, signature] = segments;
    if (segments.length !== 3 || header === undefined || payload === undefined || signature === undefined) {
      throw new TokenRejected("malformed");
    }
    if (!segments.every((segment) => SEGMENT.test(segment))) {
      throw new TokenRejected("malformed");
    }
    const parsedHeader = decodeJson(header);
    if (parsedHeader["alg"] !== "EdDSA") {
      throw new TokenRejected("unsupported_algorithm");
    }
    const key = typeof parsedHeader["kid"] === "string" ? this.keys.get(parsedHeader["kid"]) : undefined;
    if (key === undefined) {
      throw new TokenRejected("unknown_key");
    }
    if (!signatureMatches(key, `${header}.${payload}`, signature)) {
      throw new TokenRejected("bad_signature");
    }
    const claims = wellFormedClaims(decodeJson(payload));
    this.checkClaims(claims, now);
    return {
      userId: claims.sub,
      installationId: claims.installation_id,
      persona: claims.persona,
      permissions: new Set(claims.permissions),
      requestId: claims.jti,
      expiresAt: claims.exp,
    };
  }

  private checkClaims(claims: RequestClaims, now: number): void {
    if (claims.iss !== this.issuer) {
      throw new TokenRejected("wrong_issuer");
    }
    if (claims.aud !== this.audience) {
      throw new TokenRejected("wrong_audience");
    }
    if (now >= claims.exp + LEEWAY_SECONDS) {
      throw new TokenRejected("expired");
    }
    if (claims.iat > now + LEEWAY_SECONDS) {
      throw new TokenRejected("not_yet_valid");
    }
    if (claims.exp - claims.iat > MAX_LIFETIME_SECONDS) {
      throw new TokenRejected("lifetime_too_long");
    }
    if (!claims.permissions.every((permission) => this.approved.has(permission))) {
      throw new TokenRejected("permission_not_approved");
    }
  }
}

function signatureMatches(key: KeyObject, signingInput: string, signature: string): boolean {
  try {
    return verify(null, Buffer.from(signingInput), key, Buffer.from(signature, "base64url"));
  } catch {
    return false;
  }
}

function decodeJson(segment: string): Record<string, unknown> {
  let value: unknown;
  try {
    value = JSON.parse(Buffer.from(segment, "base64url").toString("utf8"));
  } catch {
    throw new TokenRejected("malformed");
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) {
    throw new TokenRejected("malformed");
  }
  return value as Record<string, unknown>;
}

function isPersona(value: unknown): value is Persona {
  return PERSONAS.some((persona) => persona === value);
}

function wellFormedClaims(claims: Record<string, unknown>): RequestClaims {
  const { iss, aud, sub, installation_id, persona, permissions, jti, iat, exp } = claims;
  const strings = [iss, aud, sub, installation_id, jti].every((value) => typeof value === "string");
  const times = Number.isInteger(iat) && Number.isInteger(exp);
  const listed = Array.isArray(permissions) && permissions.every((permission) => typeof permission === "string");
  if (!strings || !times || !listed || !isPersona(persona) || (exp as number) <= (iat as number)) {
    throw new TokenRejected("malformed");
  }
  return claims as unknown as RequestClaims;
}

export function signRequestToken(key: KeyObject, kid: string, claims: RequestClaims): string {
  const encode = (value: object) => Buffer.from(JSON.stringify(value)).toString("base64url");
  const signingInput = `${encode({ alg: "EdDSA", typ: "JWT", kid })}.${encode(claims)}`;
  return `${signingInput}.${sign(null, Buffer.from(signingInput), key).toString("base64url")}`;
}

export function publicJwk(publicKey: KeyObject, kid: string): Jwk {
  const { kty, crv, x } = publicKey.export({ format: "jwk" });
  return { kty: kty ?? "OKP", crv: crv ?? "Ed25519", x: x ?? "", kid, alg: "EdDSA", use: "sig" };
}
