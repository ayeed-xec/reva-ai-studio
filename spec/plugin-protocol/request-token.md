# Request token

Every request the host forwards to an extension carries a token that says who is calling. The host signs it; the extension checks it before doing anything else.

```http
GET /summary HTTP/1.1
Host: feedback.example.edu
Authorization: Bearer eyJhbGciOiJFZERTQSIsImtpZCI6Imhvc3QtMjAyNi0xMiIsInR5cCI6IkpXVCJ9.eyJpc3Mi...
Studio-Request-Id: 01JE8Q4V2N7Z5W3X9K6M1P0RTA
```

## Format

The token is a JWS in compact serialisation (RFC 7515) carrying a JWT (RFC 7519), signed with Ed25519 (RFC 8037).

Header:

| Field | Value |
|---|---|
| `alg` | `EdDSA` |
| `typ` | `JWT` |
| `kid` | The id of the host key that signed it |

Claims:

| Claim | Type | Meaning |
|---|---|---|
| `iss` | string | The host's origin, such as `https://studio.reva.edu.in`. Equal to `STUDIO_HOST_URL`. |
| `aud` | string | The extension's id. |
| `sub` | string | The caller's user id, a UUID. |
| `persona` | string | `student`, `faculty`, `researcher` or `admin`. |
| `permissions` | array of strings | The permissions the caller holds among those the extension defines. |
| `request_id` | string | The host's id for this request, also sent as `Studio-Request-Id`. Log it to match the host's audit record. |
| `iat` | integer | Issue time, seconds since the Unix epoch. |
| `exp` | integer | Expiry, 60 seconds after `iat`. |

## Keys

The host publishes its public keys as a JWK set (RFC 7517) at `<STUDIO_HOST_URL>/.well-known/jwks.json`. Each key has `kty` `OKP`, `crv` `Ed25519`, a `kid` and `x`. When the host rotates its key it publishes the new key at least ten minutes before signing with it, and keeps the old key published until every token signed with it has expired.

An extension caches the key set. When a token names a `kid` the cache does not hold, it fetches the set again, but at most once every 30 seconds, so a flood of tokens with invented key ids cannot turn it into a load generator against the host.

## Verification

An extension accepts a token only when every step passes, in this order. Each failure has a reason code that the SDKs report and the [test vectors](vectors/request-tokens.json) use.

| Step | Check | Reason on failure |
|---|---|---|
| 1 | The token is three base64url segments without padding, and the header and claims are JSON objects. | `malformed` |
| 2 | `alg` is `EdDSA`. Any other value, including `none`, is refused before any key is looked up. | `unsupported_algorithm` |
| 3 | `kid` is a non-empty string. | `malformed` |
| 4 | The key set holds a key with that `kid`, with `kty` `OKP` and `crv` `Ed25519`. | `unknown_key` |
| 5 | The signature over `<header>.<claims>`, as sent, verifies with that key. | `bad_signature` |
| 6 | `iss` equals `STUDIO_HOST_URL`. | `wrong_issuer` |
| 7 | `aud` is a string equal to the extension's id. | `wrong_audience` |
| 8 | `iat` and `exp` are integers, `sub` and `request_id` are non-empty strings, `persona` is one of the four personas, and `permissions` is an array of strings. | `invalid_claims` |
| 9 | `exp - iat` is between 1 and 60. | `lifetime_too_long` |
| 10 | `iat` is no more than 10 seconds after now. | `not_yet_valid` |
| 11 | `exp` is no more than 10 seconds before now. | `expired` |

The 10 seconds allow for clock drift between the host and the extension; keep both on NTP. A failure answers `401` with code `invalid_request_token` and a message naming the reason. A token that passes but lacks the route's permission answers `403` with code `permission_required`.

The token proves the request came through the host. It is not a session: do not store it, and do not send it anywhere else. To call the host, use the installation token.
