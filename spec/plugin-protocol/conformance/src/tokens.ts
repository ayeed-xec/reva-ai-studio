import { createHmac, generateKeyPairSync, randomUUID, sign, type KeyObject } from 'node:crypto';

export const TOKEN_LIFETIME_SECONDS = 60;

export interface PublicJwk {
  readonly kty: 'OKP';
  readonly crv: 'Ed25519';
  readonly kid: string;
  readonly x: string;
  readonly alg: 'EdDSA';
  readonly use: 'sig';
}

export interface SigningKey {
  readonly kid: string;
  readonly privateKey: KeyObject;
  readonly jwk: PublicJwk;
}

export type Persona = 'student' | 'faculty' | 'researcher' | 'admin';

export interface RequestClaims {
  readonly iss: string;
  readonly aud: string;
  readonly sub: string;
  readonly persona: Persona;
  readonly permissions: readonly string[];
  readonly request_id: string;
  readonly iat: number;
  readonly exp: number;
}

export interface Caller {
  readonly persona: Persona;
  readonly permissions: readonly string[];
}

export function generateSigningKey(kid: string): SigningKey {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const { x } = publicKey.export({ format: 'jwk' });
  if (x === undefined) {
    throw new Error('Node did not export the x coordinate of a new Ed25519 key');
  }
  return { kid, privateKey, jwk: { kty: 'OKP', crv: 'Ed25519', kid, x, alg: 'EdDSA', use: 'sig' } };
}

export function requestClaims(
  issuer: string,
  audience: string,
  caller: Caller,
  issuedAt: number,
): RequestClaims {
  return {
    iss: issuer,
    aud: audience,
    sub: randomUUID(),
    persona: caller.persona,
    permissions: caller.permissions,
    request_id: randomUUID(),
    iat: issuedAt,
    exp: issuedAt + TOKEN_LIFETIME_SECONDS,
  };
}

export function signToken(key: SigningKey, claims: object, header: object = jwtHeader(key.kid)): string {
  const input = `${segment(header)}.${segment(claims)}`;
  return `${input}.${sign(null, Buffer.from(input), key.privateKey).toString('base64url')}`;
}

export function unsignedToken(claims: object): string {
  return `${segment({ alg: 'none', typ: 'JWT' })}.${segment(claims)}.`;
}

export function hmacToken(secret: string, kid: string, claims: object): string {
  const input = `${segment({ alg: 'HS256', typ: 'JWT', kid })}.${segment(claims)}`;
  return `${input}.${createHmac('sha256', secret).update(input).digest('base64url')}`;
}

export function withClaimsReplaced(token: string, claims: object): string {
  const [header, , signature] = token.split('.');
  return `${header ?? ''}.${segment(claims)}.${signature ?? ''}`;
}

export function jwtHeader(kid: string): object {
  return { alg: 'EdDSA', typ: 'JWT', kid };
}

function segment(value: object): string {
  return Buffer.from(JSON.stringify(value)).toString('base64url');
}
