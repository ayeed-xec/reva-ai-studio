# REVA AI Studio extensions in TypeScript

`@reva-studio/extension-sdk` lets a Node service act as a REVA AI Studio extension. It checks that each request really came from the host, checks each webhook's signature, calls the host API for you, and includes a fake host so you can run everything on your laptop. It has no runtime dependencies beyond Node.

You need Node 22 or newer. The protocol it implements is in [`spec/plugin-protocol/v1`](../../spec/plugin-protocol/v1/README.md).

## Hello in five minutes

From the repository root:

```bash
npm --prefix sdk/typescript ci
npm --prefix sdk/typescript run build
cd examples/typescript-hello
npm install
npm run dev
```

In a second terminal:

```bash
curl http://127.0.0.1:8790/api/ext/hellots/greeting
curl -X POST -d '{"title": "Tokenisers"}' http://127.0.0.1:8790/fake/events/labs.published
curl http://127.0.0.1:8790/api/ext/hellots/greeting
```

The first call answers `"Hello, Asha Rao"` with `"labs_published": 0`; after the event it is `1`. Open `http://127.0.0.1:8790/api/ext/hellots/hello` in a browser to see the page.

## Writing your own

1. Copy `examples/typescript-hello`. Change `id`, `name` and `base_url` in `plugin.json`.
2. Declare every page, route, event and schedule in `plugin.json` first; the extension refuses to register anything that is not declared.
3. Register handlers:

```ts
import { Extension } from "@reva-studio/extension-sdk";

const extension = Extension.fromEnvironment("plugin.json");

extension
  .route("GET", "/notes/{note_id}", (request) => ({ note: request.params["note_id"], for: request.context.userId }))
  .event("labs.published", async (delivery) => {
    await extension.host.putValue("last_lab", delivery.data);
  });

await extension.listen();
```

A handler returns an object (sent as JSON), a string (sent as HTML) or a `Reply`. `request.context` holds the verified caller: `userId`, `persona`, `permissions`, `installationId`, `requestId`.

`extension.host` is the host API client: `getValue`, `putValue`, `deleteValue`, `publishEvent`, `getUser`, `getHealth`, `getSigningKeys`.

## Using your own web framework

`extension.handle(request, response)` works with any Node HTTP server, including Express. To use the checks directly:

- `new TokenVerifier(hostUrl, extensionId, approvedPermissions, jwks).verify(token, now)` returns a `RequestContext` or throws `TokenRejected` with a `code`.
- `new WebhookReceiver(secret).verify(headers, body, now)` returns a `Delivery` or throws `WebhookRejected`; `verify` claims the delivery id at once, so a second copy in flight throws `replayed`; call `markHandled(delivery)` after your handler succeeds and `release(delivery)` if it fails. Ids are kept in memory, so make handlers safe to run twice for one delivery id. `new SeenTokens().claim(context, now)` refuses a request token used twice; `Extension` does this for you.

## Fake host

`studio-fake-host plugin.json [--port 8790] [--persona student] [-- command]` serves the host API, signs proxied requests for one test person, and delivers signed webhooks when you `POST /fake/events/<event>` or `POST /fake/schedules/<name>`. With a command after `--` it starts your extension with `STUDIO_HOST_URL`, `STUDIO_INSTALLATION_TOKEN` and `STUDIO_WEBHOOK_SECRET` set; without one it prints them.

## Tests

```bash
npm --prefix sdk/typescript test
```

The tests run the shared conformance vectors in `spec/plugin-protocol/v1/conformance`.
