import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import type { Server } from "node:http";
import type { AddressInfo } from "node:net";
import { after, before, test } from "node:test";

import { Extension, FakeHost, HostClient, HostError } from "../src/index.js";
import type { Manifest } from "../src/index.js";

const SPEC = new URL("../../../../spec/plugin-protocol/v1/", import.meta.url);

const manifest: Manifest = {
  protocol: "v1",
  id: "notes",
  name: "Notes",
  version: "1.0.0",
  base_url: "http://127.0.0.1:1",
  permissions: ["shell.navigate", "people.list_users"],
  pages: [{ path: "/notes", label: "Notes", section: "Extensions", permission: "shell.navigate" }],
  routes: [
    { method: "GET", path: "/notes/{note_id}", permission: "shell.navigate" },
    { method: "GET", path: "/audit", permission: "admin.view_audit" },
  ],
  events: [{ event: "labs.published", path: "/events" }],
  schedules: [{ name: "nightly", cron: "0 2 * * *", path: "/schedules/nightly" }],
};

const host = new FakeHost(manifest);
let client: HostClient;
let server: Server;
const received: unknown[] = [];

before(async () => {
  await host.start(0);
  client = new HostClient(host.url, host.installationToken);
  const extension = new Extension(manifest, client, host.webhookSecret)
    .route("GET", "/notes/{note_id}", (request) => ({ note: request.params["note_id"], persona: request.context.persona }))
    .page("/notes", () => "<h1>Notes</h1>")
    .event("labs.published", (delivery) => {
      received.push(delivery.data);
    })
    .schedule("nightly", (delivery) => {
      received.push(delivery.type);
    });
  server = await extension.listen(0);
  host.baseUrl = `http://127.0.0.1:${(server.address() as AddressInfo).port}`;
});

after(async () => {
  server.closeAllConnections();
  server.close();
  await host.stop();
});

test("proxied route reaches the handler with a verified caller", async () => {
  const response = await fetch(`${host.url}/api/ext/notes/notes/n1`);
  assert.equal(response.status, 200);
  assert.deepEqual(await response.json(), { note: "n1", persona: "student" });
});

test("page is served as HTML", async () => {
  const response = await fetch(`${host.url}/api/ext/notes/notes`);
  assert.equal(response.headers.get("content-type"), "text/html; charset=utf-8");
  assert.equal(await response.text(), "<h1>Notes</h1>");
});

test("extension refuses a request that did not come through the host", async () => {
  const response = await fetch(`${host.baseUrl}/notes/n1`);
  assert.equal(response.status, 401);
  assert.equal(((await response.json()) as { code: string }).code, "invalid_request_token");
});

test("host refuses a route whose permission was not approved", async () => {
  assert.equal((await fetch(`${host.url}/api/ext/notes/audit`)).status, 403);
});

test("event and schedule deliveries are verified and handled", async () => {
  received.length = 0;
  assert.equal(await host.deliver("labs.published", { title: "Tokenisers" }), 200);
  assert.equal(await host.trigger("nightly"), 200);
  assert.deepEqual(received, [{ title: "Tokenisers" }, "schedule.nightly"]);
});

test("forged webhook is refused", async () => {
  received.length = 0;
  const secret = host.webhookSecret;
  host.webhookSecret = "not-the-installation-secret";
  assert.equal(await host.deliver("labs.published", {}), 401);
  host.webhookSecret = secret;
  assert.deepEqual(received, []);
});

test("client reaches every host endpoint", async () => {
  assert.equal(await client.getValue("count"), undefined);
  assert.equal((await client.putValue("count", 3)).value, 3);
  assert.equal((await client.getValue("count"))?.value, 3);
  await client.deleteValue("count");
  assert.equal(await client.getValue("count"), undefined);
  await client.publishEvent("notes.saved", { note: "n1" });
  assert.equal(host.published.at(-1)?.type, "notes.saved");
  assert.equal((await client.getUser(host.user.id)).display_name, "Asha Rao");
  assert.equal((await client.getHealth()).installation_id, host.installationId);
  assert.equal((await client.getSigningKeys()).keys[0]?.crv, "Ed25519");
});

test("client reports the host's reason for a refusal", async () => {
  await assert.rejects(client.publishEvent("labs.published", {}), (error) => error instanceof HostError && error.code === "event_outside_namespace");
});

test("down extension answers unavailable", async () => {
  const running = host.baseUrl;
  host.baseUrl = "http://127.0.0.1:1";
  const response = await fetch(`${host.url}/api/ext/notes/notes/n1`);
  host.baseUrl = running;
  assert.equal(response.status, 503);
  assert.equal(((await response.json()) as { code: string }).code, "extension_unavailable");
});

test("client has a method for every OpenAPI operation", () => {
  const document = JSON.parse(readFileSync(new URL("openapi.json", SPEC), "utf8")) as {
    paths: Record<string, Record<string, { operationId?: string }>>;
  };
  const operations = Object.values(document.paths).flatMap((item) => Object.values(item).flatMap((operation) => operation.operationId ?? []));
  for (const operation of operations) {
    assert.equal(typeof (HostClient.prototype as unknown as Record<string, unknown>)[operation], "function", operation);
  }
});
