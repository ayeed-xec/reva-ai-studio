import { createHmac } from 'node:crypto';
import { writeFile } from 'node:fs/promises';
import { deliveryBody, signDelivery, type SignedDelivery } from './deliveries.ts';
import {
  generateSigningKey,
  hmacToken,
  signToken,
  unsignedToken,
  withClaimsReplaced,
  type RequestClaims,
} from './tokens.ts';

const NOW = 1796200000;
const ISSUER = 'https://studio.example.test';
const AUDIENCE = 'lab-feedback';
const CURRENT_SECRET = 'vector-secret-current-not-used-anywhere-else';
const RETIRED_SECRET = 'vector-secret-retired-not-used-anywhere-else';

interface TokenCase {
  readonly name: string;
  readonly token: string;
  readonly reason: string | null;
  readonly claims?: object;
}

interface DeliveryCase {
  readonly name: string;
  readonly headers: Readonly<Record<string, string>>;
  readonly body: string;
  readonly reason: string | null;
}

function claims(overrides: Readonly<Record<string, unknown>> = {}): Readonly<Record<string, unknown>> {
  const base: RequestClaims = {
    iss: ISSUER,
    aud: AUDIENCE,
    sub: '6f1d3c2a-8b4e-4f5a-9c7d-2e1b0a9f8e7d',
    persona: 'faculty',
    permissions: ['lab-feedback.view'],
    request_id: '01JE8Q4V2N7Z5W3X9K6M1P0RTA',
    iat: NOW - 5,
    exp: NOW + 55,
  };
  return { ...base, ...overrides };
}

function without(name: string): Readonly<Record<string, unknown>> {
  return Object.fromEntries(Object.entries(claims()).filter(([key]) => key !== name));
}

function tokenCases(): { jwks: object; cases: TokenCase[] } {
  const host = generateSigningKey('host-2026-12');
  const stranger = generateSigningKey('host-2026-12');
  const signed = (name: string, body: object, reason: string | null): TokenCase => ({
    name,
    token: signToken(host, body),
    reason,
    ...(reason === null ? { claims: body } : {}),
  });
  const valid = signToken(host, claims());
  const [, validClaims] = valid.split('.');
  return {
    jwks: { keys: [host.jwk] },
    cases: [
      signed('a fresh token', claims(), null),
      signed('a token that expired within the 10 second allowance', claims({ iat: NOW - 68, exp: NOW - 8 }), null),
      signed('a token issued within the 10 second allowance ahead of now', claims({ iat: NOW + 8, exp: NOW + 68 }), null),
      { name: 'text that is not a token', token: 'not-a-token', reason: 'malformed' },
      { name: 'a header that is not JSON', token: `bm90IGpzb24.${validClaims ?? ''}.c2ln`, reason: 'malformed' },
      { name: 'an unsigned token', token: unsignedToken(claims()), reason: 'unsupported_algorithm' },
      { name: 'a token signed with HS256 using the public key', token: hmacToken(host.jwk.x, host.kid, claims()), reason: 'unsupported_algorithm' },
      { name: 'a token without a key id', token: signToken(host, claims(), { alg: 'EdDSA', typ: 'JWT' }), reason: 'malformed' },
      { name: 'a token naming a key the host does not publish', token: signToken(generateSigningKey('retired-key'), claims()), reason: 'unknown_key' },
      { name: 'a token signed by another key under the host key id', token: signToken(stranger, claims()), reason: 'bad_signature' },
      { name: 'a token whose permissions were changed after signing', token: withClaimsReplaced(valid, claims({ permissions: ['lab-feedback.view', 'lab-feedback.manage'] })), reason: 'bad_signature' },
      signed('a token from another issuer', claims({ iss: 'https://elsewhere.example.test' }), 'wrong_issuer'),
      signed('a token for another extension', claims({ aud: 'lab-badges' }), 'wrong_audience'),
      signed('a token whose audience is a list', claims({ aud: [AUDIENCE] }), 'wrong_audience'),
      signed('a token with an unknown persona', claims({ persona: 'superuser' }), 'invalid_claims'),
      signed('a token without a request id', without('request_id'), 'invalid_claims'),
      signed('a token whose permissions are not a list', claims({ permissions: 'lab-feedback.view' }), 'invalid_claims'),
      signed('a token without an expiry', without('exp'), 'invalid_claims'),
      signed('a token that lives for an hour', claims({ exp: NOW + 3595 }), 'lifetime_too_long'),
      signed('a token issued 30 seconds in the future', claims({ iat: NOW + 30, exp: NOW + 90 }), 'not_yet_valid'),
      signed('a token that expired 40 seconds ago', claims({ iat: NOW - 100, exp: NOW - 40 }), 'expired'),
    ],
  };
}

function deliveryCases(): DeliveryCase[] {
  const event = deliveryBody(
    'labs.lab_published',
    { lab_id: '2b7e4c1a-5d3f-4e8b-9a6c-1f0e2d3c4b5a', version: 3, title: 'Attention from scratch' },
    new Date((NOW - 2) * 1000),
  );
  const body = JSON.stringify(event);
  const sign = (timestamp: number, payload = body, secrets = [CURRENT_SECRET], id = event.id) =>
    signDelivery(secrets, id, timestamp, payload);
  const valid = sign(NOW);
  const header = (name: string, value: string | undefined): SignedDelivery => {
    const headers = Object.fromEntries(Object.entries(valid.headers).filter(([key]) => key !== name));
    return { body, headers: value === undefined ? headers : { ...headers, [name]: value } };
  };
  const delivery = (name: string, signed: SignedDelivery, reason: string | null): DeliveryCase => ({
    name,
    headers: signed.headers,
    body: signed.body,
    reason,
  });
  const bodyOnly = `v1=${createHmac('sha256', CURRENT_SECRET).update(body).digest('hex')}`;
  const withoutData = JSON.stringify({ id: event.id, type: event.type, occurred_at: event.occurred_at });
  return [
    delivery('a delivery signed now', valid, null),
    delivery('a delivery signed exactly 300 seconds ago', sign(NOW - 300), null),
    delivery('a delivery signed with the retired and the current secret', sign(NOW, body, [RETIRED_SECRET, CURRENT_SECRET]), null),
    delivery('a delivery that also carries a signature of an unknown scheme', header('studio-delivery-signature', `v0=deadbeef ${valid.headers['studio-delivery-signature'] ?? ''}`), null),
    delivery('a delivery without a signature', header('studio-delivery-signature', undefined), 'missing_header'),
    delivery('a delivery without a timestamp', header('studio-delivery-timestamp', undefined), 'missing_header'),
    delivery('a delivery without an id', header('studio-delivery-id', undefined), 'missing_header'),
    delivery('a delivery whose timestamp is not a number', header('studio-delivery-timestamp', 'yesterday'), 'malformed_timestamp'),
    delivery('a delivery signed 301 seconds ago', sign(NOW - 301), 'timestamp_out_of_range'),
    delivery('a delivery signed 301 seconds ahead', sign(NOW + 301), 'timestamp_out_of_range'),
    delivery('a delivery signed only with the retired secret', sign(NOW, body, [RETIRED_SECRET]), 'bad_signature'),
    delivery('a delivery whose body changed after signing', { headers: valid.headers, body: body.replace('Attention', 'Retention') }, 'bad_signature'),
    delivery('a delivery whose signature leaves out the timestamp', header('studio-delivery-signature', bodyOnly), 'bad_signature'),
    delivery('a signed delivery whose body is not JSON', sign(NOW, 'labs.lab_published'), 'malformed_body'),
    delivery('a signed delivery without data', sign(NOW, withoutData), 'malformed_body'),
    delivery('a signed delivery whose header id differs from the body id', sign(NOW, body, [CURRENT_SECRET], '9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d'), 'id_mismatch'),
  ];
}

const vectors = new URL('../../vectors/', import.meta.url);
const tokens = tokenCases();
await writeFile(
  new URL('request-tokens.json', vectors),
  `${JSON.stringify({ issuer: ISSUER, audience: AUDIENCE, now: NOW, jwks: tokens.jwks, cases: tokens.cases }, null, 2)}\n`,
);
await writeFile(
  new URL('deliveries.json', vectors),
  `${JSON.stringify({ secrets: [CURRENT_SECRET], now: NOW, cases: deliveryCases() }, null, 2)}\n`,
);
