import assert from "node:assert/strict";
import { generateKeyPairSync } from "node:crypto";
import { readFileSync } from "node:fs";
import { test } from "node:test";

import { SeenTokens, TokenRejected, TokenVerifier, WebhookReceiver, WebhookRejected, webhookSignature } from "../src/index.js";
import type { KeySet } from "../src/index.js";
import { publicJwk, signRequestToken } from "../src/token.js";

const SPEC = new URL("../../../../spec/plugin-protocol/v1/", import.meta.url);

function load<T>(name: string): T {
  return JSON.parse(readFileSync(new URL(name, SPEC), "utf8")) as T;
}

interface TokenSuite {
  jwks: KeySet;
  verifier: { issuer: string; audience: string; approved_permissions: string[] };
  cases: { name: string; now: number; token: string; expect: { result: string; context?: Record<string, unknown> } }[];
}

interface WebhookSuite {
  secret: string;
  cases: {
    name: string;
    now: number;
    deliveries: { headers: Record<string, string>; body: string; signature?: string }[];
    expect: string[];
  }[];
}

const tokens = load<TokenSuite>("conformance/request-tokens.json");
const webhooks = load<WebhookSuite>("conformance/webhooks.json");

test("every request-token vector gives the expected result", () => {
  const { issuer, audience, approved_permissions } = tokens.verifier;
  const verifier = new TokenVerifier(issuer, audience, approved_permissions, tokens.jwks);
  for (const vector of tokens.cases) {
    let result: { result: string; context?: Record<string, unknown> };
    try {
      const context = verifier.verify(vector.token, vector.now);
      result = {
        result: "valid",
        context: {
          user_id: context.userId,
          installation_id: context.installationId,
          persona: context.persona,
          permissions: [...context.permissions].sort(),
          request_id: context.requestId,
          expires_at: context.expiresAt,
        },
      };
    } catch (error) {
      assert.ok(error instanceof TokenRejected, vector.name);
      result = { result: error.code };
    }
    assert.equal(result.result, vector.expect.result, vector.name);
    if (vector.expect.context !== undefined) {
      assert.deepEqual(result.context, vector.expect.context, vector.name);
    }
  }
});

test("tokens this SDK signs verify with its published key", () => {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const now = 1798761600;
  const verifier = new TokenVerifier("https://studio.test", "hello", ["shell.navigate"], { keys: [publicJwk(publicKey, "k1")] });
  const token = signRequestToken(privateKey, "k1", {
    iss: "https://studio.test",
    aud: "hello",
    sub: "u1",
    installation_id: "i1",
    persona: "faculty",
    permissions: ["shell.navigate"],
    jti: "r1",
    iat: now,
    exp: now + 60,
  });
  assert.equal(verifier.verify(token, now).persona, "faculty");
});

test("a request token is accepted once until it expires", () => {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const now = 1798761600;
  const verifier = new TokenVerifier("https://studio.test", "hello", ["shell.navigate"], { keys: [publicJwk(publicKey, "k1")] });
  const token = signRequestToken(privateKey, "k1", {
    iss: "https://studio.test",
    aud: "hello",
    sub: "u1",
    installation_id: "i1",
    persona: "faculty",
    permissions: ["shell.navigate"],
    jti: "r1",
    iat: now,
    exp: now + 60,
  });
  const seen = new SeenTokens();
  seen.claim(verifier.verify(token, now), now);
  assert.throws(
    () => seen.claim(verifier.verify(token, now + 30), now + 30),
    (error: unknown) => error instanceof TokenRejected && error.code === "replayed",
  );
});

test("a delivery in flight is not accepted twice and is accepted again once released", () => {
  const secret = "whsec_fixture";
  const now = 1798761600;
  const body = Buffer.from(
    JSON.stringify({ id: "d1", type: "labs.published", occurred_at: "2026-12-01T00:00:00Z", installation_id: "i1", data: {} }),
  );
  const headers = { "studio-webhook-timestamp": String(now), "studio-webhook-signature": webhookSignature(secret, now, body) };
  const receiver = new WebhookReceiver(secret);
  const replayed = (error: unknown) => error instanceof WebhookRejected && error.code === "replayed";
  const first = receiver.verify(headers, body, now);
  assert.throws(() => receiver.verify(headers, body, now), replayed);
  receiver.release(first);
  receiver.markHandled(receiver.verify(headers, body, now));
  assert.throws(() => receiver.verify(headers, body, now), replayed);
});

test("every webhook vector gives the expected results", () => {
  for (const vector of webhooks.cases) {
    const receiver = new WebhookReceiver(webhooks.secret);
    const results = vector.deliveries.map((delivery) => {
      try {
        receiver.markHandled(receiver.verify(delivery.headers, Buffer.from(delivery.body), vector.now));
        return "valid";
      } catch (error) {
        assert.ok(error instanceof WebhookRejected, vector.name);
        return error.code;
      }
    });
    assert.deepEqual(results, vector.expect, vector.name);
  }
});

test("the signer produces the published signature", () => {
  const signed = webhooks.cases.flatMap((vector) => vector.deliveries).filter((delivery) => delivery.signature !== undefined);
  assert.ok(signed.length > 0);
  for (const delivery of signed) {
    const timestamp = Number(delivery.headers["Studio-Webhook-Timestamp"]);
    assert.equal(webhookSignature(webhooks.secret, timestamp, Buffer.from(delivery.body)), delivery.signature);
  }
});
