import assert from "node:assert/strict";
import { type ChildProcess, spawn } from "node:child_process";
import { setTimeout as sleep } from "node:timers/promises";
import { fileURLToPath } from "node:url";
import { after, before, test } from "node:test";

const HERE = fileURLToPath(new URL("../../", import.meta.url));
const FAKE_HOST = fileURLToPath(new URL("../../node_modules/@reva-studio/extension-sdk/dist/src/cli.js", import.meta.url));
const HOST = "http://127.0.0.1:8790";

let runner: ChildProcess;

async function greeting(): Promise<{ message: string; labs_published: number }> {
  const response = await fetch(`${HOST}/api/ext/hellots/greeting`);
  assert.equal(response.status, 200);
  return (await response.json()) as { message: string; labs_published: number };
}

async function waitForGreeting(deadline: number): Promise<void> {
  while (Date.now() < deadline) {
    const status = await fetch(`${HOST}/api/ext/hellots/greeting`).then(
      (response) => response.status,
      () => 0,
    );
    if (status === 200) {
      return;
    }
    await sleep(200);
  }
  throw new Error("The extension did not answer through the fake host within 20 seconds.");
}

before(async () => {
  runner = spawn(process.execPath, [FAKE_HOST, "plugin.json", "--", process.execPath, "dist/src/hello.js"], {
    cwd: HERE,
    stdio: "inherit",
    detached: true,
  });
  await waitForGreeting(Date.now() + 20_000);
});

after(() => {
  if (runner.pid !== undefined) {
    process.kill(-runner.pid, "SIGTERM");
  }
});

test("route greets the signed-in person", async () => {
  assert.equal((await greeting()).message, "Hello, Asha Rao");
});

test("page shows the greeting", async () => {
  const response = await fetch(`${HOST}/api/ext/hellots/hello`);
  assert.equal(response.status, 200);
  assert.match(await response.text(), /<h1>Hello, Asha Rao<\/h1>/);
});

test("published lab event is counted", async () => {
  const before = (await greeting()).labs_published;
  const response = await fetch(`${HOST}/fake/events/labs.published`, { method: "POST", body: '{"title": "Tokenisers"}' });
  assert.deepEqual(await response.json(), { extension_status: 200 });
  assert.equal((await greeting()).labs_published, before + 1);
});
