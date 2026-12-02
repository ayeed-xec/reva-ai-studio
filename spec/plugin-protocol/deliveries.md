# Deliveries: events and scheduled callbacks

The host sends two kinds of request that no person started: an event the extension subscribed to, and a callback for a schedule the extension created. Both are **deliveries**: a JSON body signed with the installation's webhook secret.

```http
POST /webhooks/studio HTTP/1.1
Host: feedback.example.edu
Content-Type: application/json
Studio-Delivery-Id: 0193a4d2-7c1e-7b55-9f0e-5c2f3c1d8a61
Studio-Delivery-Timestamp: 1796200000
Studio-Delivery-Signature: v1=4f1c0a9e...

{"id":"0193a4d2-7c1e-7b55-9f0e-5c2f3c1d8a61","type":"labs.lab_published","occurred_at":"2026-12-02T09:30:00Z","data":{"lab_id":"..."}}
```

## Body

| Field | Type | Meaning |
|---|---|---|
| `id` | string | The delivery's id, a UUID. Retries of the same delivery keep it. |
| `type` | string | The event type, such as `labs.lab_published`, or `schedule.fired` for a callback. |
| `occurred_at` | string | When the event happened or the schedule fired, RFC 3339 in UTC. |
| `data` | object | The event's fields (see [events.md](events.md)), or for `schedule.fired`: `schedule_id`, `callback` and the `payload` given when the schedule was created. |

Events go to `webhook.path`; a callback goes to the path of the manifest's callback with that name.

## Signature

| Header | Value |
|---|---|
| `Studio-Delivery-Id` | The body's `id`. |
| `Studio-Delivery-Timestamp` | When this attempt was signed, in whole seconds since the Unix epoch. Each retry is signed again. |
| `Studio-Delivery-Signature` | One or more space-separated signatures, each `v1=` followed by a lower-case hex HMAC-SHA256. |

The signed content is the timestamp, a full stop, and the body exactly as sent, byte for byte:

```text
HMAC-SHA256(key = UTF-8 bytes of the webhook secret, message = "<timestamp>.<body>")
```

While an admin rotates the secret, the host signs with the new and the old secret and sends both signatures. An extension configured with either secret accepts the delivery. Signatures with a scheme other than `v1` are ignored, so a later version can add one.

## Verification

An extension accepts a delivery only when every step passes, in this order. Each failure has a reason code that the SDKs report and the [test vectors](vectors/deliveries.json) use.

| Step | Check | Reason on failure |
|---|---|---|
| 1 | All three headers are present. | `missing_header` |
| 2 | The timestamp is a decimal integer. | `malformed_timestamp` |
| 3 | The timestamp is no more than 300 seconds from now, in either direction. | `timestamp_out_of_range` |
| 4 | At least one `v1` signature equals the HMAC computed with one of the configured secrets. Compare in constant time. | `bad_signature` |
| 5 | The body is a JSON object with string `id`, `type` and `occurred_at` and an object `data`. | `malformed_body` |
| 6 | The body's `id` equals `Studio-Delivery-Id`. | `id_mismatch` |

A failure answers `401` with code `invalid_delivery` and a message naming the reason.

## Acknowledgement, retries and duplicates

The host writes every delivery to its outbox in the same transaction as the change that caused it, and sends it at least once. A `2xx` answer within 10 seconds acknowledges it. Anything else, or no answer, is retried with exponential backoff, from 10 seconds up to one hour between attempts, for 24 hours; after that the delivery is marked failed in the admin console.

So an extension sees some deliveries more than once. It uses the delivery `id` to make handling idempotent, for example by recording handled ids in the key-value store, and answers `2xx` to a delivery it has already handled. Work that takes longer than a few seconds is queued and acknowledged first. Deliveries are not ordered; use `occurred_at` when order matters.

The 300-second window means a captured delivery cannot be replayed later; the id check means it cannot be replayed under a fresh id within the window.
