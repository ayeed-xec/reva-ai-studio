#!/usr/bin/env node
import { spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { parseArgs } from "node:util";

import { FakeHost } from "./fake-host.js";
import type { Manifest } from "./manifest.js";
import type { Persona } from "./token.js";

const USAGE = "Usage: studio-fake-host plugin.json [--port 8790] [--persona student] [-- command that starts the extension]";
const PERSONAS: readonly string[] = ["student", "faculty", "researcher", "admin"];

const separator = process.argv.indexOf("--");
const own = separator === -1 ? process.argv.slice(2) : process.argv.slice(2, separator);
const command = separator === -1 ? [] : process.argv.slice(separator + 1);
const { values, positionals } = parseArgs({
  args: own,
  allowPositionals: true,
  options: { port: { type: "string", default: "8790" }, persona: { type: "string", default: "student" } },
});
const [manifestPath] = positionals;
if (manifestPath === undefined || !PERSONAS.includes(values.persona)) {
  console.error(USAGE);
  process.exit(2);
}

const manifest = JSON.parse(readFileSync(manifestPath, "utf8")) as Manifest;
const host = await new FakeHost(manifest, values.persona as Persona).start(Number(values.port));
const base = `${host.url}/api/ext/${manifest.id}`;
console.log(`Fake host on ${host.url} for ${manifest.id} at ${host.baseUrl}`);
for (const route of manifest.routes ?? []) {
  console.log(`  ${route.method} ${base}${route.path}`);
}
for (const page of manifest.pages ?? []) {
  console.log(`  page ${base}${page.path}`);
}
for (const event of manifest.events ?? []) {
  console.log(`  send ${event.event}: curl -X POST -d '{}' ${host.url}/fake/events/${event.event}`);
}

const [program, ...programArguments] = command;
if (program === undefined) {
  for (const [name, value] of Object.entries(host.environment())) {
    console.log(`export ${name}=${value}`);
  }
  console.log("Start the extension with these variables. Press Ctrl-C to stop.");
} else {
  const child = spawn(program, programArguments, { stdio: "inherit", env: { ...process.env, ...host.environment() } });
  const stop = () => {
    child.kill("SIGTERM");
  };
  process.on("SIGINT", stop);
  process.on("SIGTERM", stop);
  child.on("exit", (code) => {
    void host.stop().then(() => process.exit(code ?? 1));
  });
}
