# REVA AI Studio extension SDK for TypeScript

Build an extension for REVA AI Studio on Node 20 or later. The SDK implements [plugin protocol v1](../../spec/plugin-protocol): it serves your manifest, checks the request token on every route, checks the signature on every delivery, gives you a typed client for the host API, and runs your extension against a fake host on your machine.

## Write an extension

```ts
import { Extension, json, serve, settingsFromEnvironment } from '@reva-studio/extension';
import { awardFullMarks } from './badges.ts';

const extension = new Extension({
  id: 'lab-badges',
  name: 'Lab badges',
  version: '1.0.0',
  permissions: [{ name: 'lab-badges.view', description: 'See your own lab badges', personas: ['student'] }],
  hostPermissions: ['kv.read', 'kv.write', 'grading.review'],
})
  .route('GET', '/badges', 'lab-badges.view', async ({ caller, host }) => {
    const { data } = await host.GET('/api/extensions/v1/kv/{key}', { params: { path: { key: `badges:${caller.userId}` } } });
    return json({ badges: data?.value ?? [] });
  })
  .page({ path: 'badges', label: 'Lab badges', element: 'lab-badges-page', permission: 'lab-badges.view' })
  .module('/ui/badges.js', new URL('ui/badges.js', import.meta.url))
  .on('grading.submission_graded', awardFullMarks);

const settings = settingsFromEnvironment();
await serve(await extension.handler(settings), settings.port);
```

- `route(method, path, permission, handler)` adds a route the host forwards from `/api/ext/<id>/<path>`. The handler runs only for a caller whose verified token holds `permission`; it receives the `caller`, the path `params`, the `request` and the `host` client.
- `page()` and `module()` add a page: the module is an ES module that defines the page's custom element ([ui.md](../../spec/plugin-protocol/ui.md)).
- `on(type, handler)` subscribes to an event; `callback(name, path, handler)` declares a callback for schedules. Both handlers receive a verified `delivery` and the `host` client. A handler that throws answers `500`, so the host delivers again.
- `extension.handler(settings)` returns a `(Request) => Promise<Response>` function, so the extension runs on any server that speaks the Fetch API; `serve()` runs it on Node's HTTP server.

`settingsFromEnvironment()` reads `STUDIO_HOST_URL`, `STUDIO_EXTENSION_URL`, `STUDIO_INSTALLATION_TOKEN`, `STUDIO_WEBHOOK_SECRET` and `PORT`.

To check tokens and deliveries inside another framework, use `RequestTokenVerifier` with a `RemoteKeySet`, and `DeliveryVerifier`, directly. Both throw an error whose `reason` is one of the codes in the protocol.

## Call the host

`createHostClient(hostUrl, installationToken)` returns an [openapi-fetch](https://openapi-ts.dev/openapi-fetch/) client typed from [host-api.openapi.json](../../spec/plugin-protocol/host-api.openapi.json). Every call has a 10 second timeout. The types in `src/hostSchema.ts` are generated; after the document changes, run:

```bash
npm --prefix sdk/typescript run generate:host-api
```

## Run it locally

`studio-extension-dev` starts a fake host and your extension, and lets you act as any persona:

```bash
npm --prefix sdk/typescript run example:dev
```

| Open or send | To |
|---|---|
| `http://127.0.0.1:7700/ext/<id>/<page>` | see a page as the persona |
| `http://127.0.0.1:7700/api/ext/<id>/<path>` | call a route as the persona; the header `Studio-Dev-Persona` switches persona per request |
| `POST http://127.0.0.1:7700/dev/events/<type>` with the event data | deliver a signed event |
| `POST http://127.0.0.1:7700/dev/callbacks/<name>` with a payload | fire a callback |

## Test it

`FakeHost.start(installation)` serves the key set and the whole host API in memory. It mints request tokens (`requestToken`), signs deliveries (`signedDelivery`), gives the settings that wire your extension to it (`settingsFor`) and records published events (`published`). See [examples/lab-badges/extension.test.ts](examples/lab-badges/extension.test.ts).

Then prove the extension follows the protocol with the [conformance suite](../../spec/plugin-protocol/conformance):

```bash
npm --prefix spec/plugin-protocol/conformance run check -- --launch "node --conditions=source sdk/typescript/examples/lab-badges/main.ts"
```

## The example

[examples/lab-badges](examples/lab-badges) awards a badge to a student who scores full marks on a lab. It adds a page that lists the student's badges, routes to read them and to start a weekly digest, subscriptions to `labs.lab_published` and `grading.submission_graded`, and a weekly callback that publishes `lab-badges.digest_ready`.

## Develop the SDK

```bash
npm ci --prefix sdk/typescript
```

```bash
npm --prefix sdk/typescript run lint && npm --prefix sdk/typescript run typecheck && npm --prefix sdk/typescript test && npm --prefix sdk/typescript run build
```

The scripts, the example and the dev runner run TypeScript directly, which needs Node 22.18 or later; the built package in `dist/` runs on Node 20.
