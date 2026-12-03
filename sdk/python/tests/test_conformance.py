import json
import unittest
from pathlib import Path

import jsonschema
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

from studio_extension import SeenTokens, TokenRejected, TokenVerifier, WebhookReceiver, WebhookRejected, webhook_signature
from studio_extension.token import public_jwk, sign_request_token

SPEC = Path(__file__).resolve().parents[3] / "spec" / "plugin-protocol" / "v1"


def load(name: str) -> dict:
    return json.loads((SPEC / name).read_text())


def token_result(verifier: TokenVerifier, case: dict) -> dict:
    try:
        context = verifier.verify(case["token"], case["now"])
    except TokenRejected as rejected:
        return {"result": rejected.code}
    return {
        "result": "valid",
        "context": {
            "user_id": context.user_id,
            "installation_id": context.installation_id,
            "persona": context.persona,
            "permissions": sorted(context.permissions),
            "request_id": context.request_id,
            "expires_at": context.expires_at,
        },
    }


def webhook_results(secret: str, case: dict) -> list[str]:
    receiver = WebhookReceiver(secret)
    results = []
    for delivery in case["deliveries"]:
        try:
            accepted = receiver.verify(delivery["headers"], delivery["body"].encode(), case["now"])
        except WebhookRejected as rejected:
            results.append(rejected.code)
            continue
        receiver.mark_handled(accepted)
        results.append("valid")
    return results


class RequestTokenVectors(unittest.TestCase):
    def test_every_token_vector_gives_the_expected_result(self):
        suite = load("conformance/request-tokens.json")
        settings = suite["verifier"]
        verifier = TokenVerifier.from_jwks(settings["issuer"], settings["audience"], settings["approved_permissions"], suite["jwks"])
        for case in suite["cases"]:
            with self.subTest(case["name"]):
                result = token_result(verifier, case)
                expected = case["expect"]
                self.assertEqual(result["result"], expected["result"])
                if "context" in expected:
                    self.assertEqual(result["context"], expected["context"])

    def test_tokens_this_sdk_signs_verify_with_its_published_key(self):
        key = Ed25519PrivateKey.generate()
        now = 1798761600
        verifier = TokenVerifier.from_jwks("https://studio.test", "hello", ["shell.navigate"], {"keys": [public_jwk(key, "k1")]})
        payload = {
            "iss": "https://studio.test",
            "aud": "hello",
            "sub": "u1",
            "installation_id": "i1",
            "persona": "faculty",
            "permissions": ["shell.navigate"],
            "jti": "r1",
            "iat": now,
            "exp": now + 60,
        }
        context = verifier.verify(sign_request_token(key, "k1", payload), now)
        self.assertEqual(context.persona, "faculty")

    def test_a_request_token_is_accepted_once_until_it_expires(self):
        key = Ed25519PrivateKey.generate()
        now = 1798761600
        verifier = TokenVerifier.from_jwks("https://studio.test", "hello", ["shell.navigate"], {"keys": [public_jwk(key, "k1")]})
        token = sign_request_token(key, "k1", {
            "iss": "https://studio.test",
            "aud": "hello",
            "sub": "u1",
            "installation_id": "i1",
            "persona": "faculty",
            "permissions": ["shell.navigate"],
            "jti": "r1",
            "iat": now,
            "exp": now + 60,
        })
        seen = SeenTokens()
        seen.claim(verifier.verify(token, now), now)
        with self.assertRaises(TokenRejected) as replayed:
            seen.claim(verifier.verify(token, now + 30), now + 30)
        self.assertEqual(replayed.exception.code, "replayed")


class WebhookVectors(unittest.TestCase):
    def test_every_webhook_vector_gives_the_expected_results(self):
        suite = load("conformance/webhooks.json")
        for case in suite["cases"]:
            with self.subTest(case["name"]):
                self.assertEqual(webhook_results(suite["secret"], case), case["expect"])

    def test_a_delivery_in_flight_is_not_accepted_twice_and_is_accepted_again_once_released(self):
        secret = "whsec_fixture"
        now = 1798761600
        body = json.dumps({"id": "d1", "type": "labs.published", "occurred_at": "2026-12-01T00:00:00Z", "installation_id": "i1", "data": {}}).encode()
        headers = {"Studio-Webhook-Timestamp": str(now), "Studio-Webhook-Signature": webhook_signature(secret, now, body)}
        receiver = WebhookReceiver(secret)
        first = receiver.verify(headers, body, now)
        with self.assertRaises(WebhookRejected) as replayed:
            receiver.verify(headers, body, now)
        self.assertEqual(replayed.exception.code, "replayed")
        receiver.release(first)
        receiver.mark_handled(receiver.verify(headers, body, now))
        with self.assertRaises(WebhookRejected):
            receiver.verify(headers, body, now)

    def test_signer_produces_the_published_signature(self):
        suite = load("conformance/webhooks.json")
        for case in suite["cases"]:
            for delivery in case["deliveries"]:
                if "signature" in delivery:
                    timestamp = int(delivery["headers"]["Studio-Webhook-Timestamp"])
                    signature = webhook_signature(suite["secret"], timestamp, delivery["body"].encode())
                    self.assertEqual(signature, delivery["signature"])


class ManifestVectors(unittest.TestCase):
    def test_schema_accepts_exactly_the_valid_manifests(self):
        validator = jsonschema.Draft202012Validator(load("manifest.schema.json"))
        for case in load("conformance/manifests.json")["cases"]:
            with self.subTest(case["name"]):
                self.assertEqual(validator.is_valid(case["manifest"]), case["valid"])

    def test_every_example_manifest_follows_the_schema(self):
        validator = jsonschema.Draft202012Validator(load("manifest.schema.json"))
        examples = sorted((SPEC.parents[2] / "examples").glob("*/plugin.json"))
        self.assertEqual(len(examples), 2)
        for manifest in examples:
            with self.subTest(manifest.parent.name):
                validator.validate(json.loads(manifest.read_text()))


if __name__ == "__main__":
    unittest.main()
