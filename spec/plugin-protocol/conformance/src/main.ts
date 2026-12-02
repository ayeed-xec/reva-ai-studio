import { randomBytes } from 'node:crypto';
import { parseArgs } from 'node:util';
import { loadManifest, suite, type Target } from './checks.ts';
import { FakeHost } from './fakeHost.ts';
import { freePort, launch, type Launched } from './launch.ts';
import { generateSigningKey } from './tokens.ts';

const USAGE = `Check an extension against the REVA AI Studio plugin protocol v1.

  node src/main.ts --launch "<command>"
      Start the extension with a fresh STUDIO_HOST_URL, STUDIO_EXTENSION_URL,
      STUDIO_INSTALLATION_TOKEN, STUDIO_WEBHOOK_SECRET and PORT, then check it.

  node src/main.ts --extension-url <url> --host-port <port>
      Check an extension that is already running. Start it with
      STUDIO_HOST_URL=http://127.0.0.1:<port> and the same STUDIO_INSTALLATION_TOKEN
      and STUDIO_WEBHOOK_SECRET that this command sees.
`;

interface Setup {
  readonly extensionUrl: string;
  readonly hostPort: number;
  readonly installationToken: string;
  readonly secret: string;
  readonly start: (hostUrl: string) => Promise<Launched | undefined>;
}

function required(name: string): string {
  const value = process.env[name];
  if (value === undefined || value === '') {
    throw new Error(`set ${name} to the value the extension was started with`);
  }
  return value;
}

async function setup(): Promise<Setup | undefined> {
  const { values } = parseArgs({
    options: { launch: { type: 'string' }, 'extension-url': { type: 'string' }, 'host-port': { type: 'string' } },
  });
  if (values.launch !== undefined) {
    const command = values.launch;
    const port = await freePort();
    const extensionUrl = `http://127.0.0.1:${String(port)}`;
    const installationToken = randomBytes(24).toString('base64url');
    const secret = randomBytes(32).toString('hex');
    const environment = (hostUrl: string) => ({
      STUDIO_HOST_URL: hostUrl,
      STUDIO_EXTENSION_URL: extensionUrl,
      STUDIO_INSTALLATION_TOKEN: installationToken,
      STUDIO_WEBHOOK_SECRET: secret,
      PORT: String(port),
    });
    return {
      extensionUrl,
      hostPort: 0,
      installationToken,
      secret,
      start: (hostUrl) => launch(command, environment(hostUrl), `${extensionUrl}/healthz`),
    };
  }
  const extensionUrl = values['extension-url'];
  const hostPort = Number(values['host-port']);
  if (extensionUrl === undefined || !Number.isInteger(hostPort) || hostPort <= 0) {
    return undefined;
  }
  return {
    extensionUrl: extensionUrl.replace(/\/+$/, ''),
    hostPort,
    installationToken: required('STUDIO_INSTALLATION_TOKEN'),
    secret: required('STUDIO_WEBHOOK_SECRET').split(' ')[0] ?? '',
    start: () => Promise.resolve(undefined),
  };
}

function report(name: string, problem: string | undefined): boolean {
  process.stdout.write(problem === undefined ? `ok    ${name}\n` : `FAIL  ${name}\n      ${problem}\n`);
  return problem === undefined;
}

async function check(given: Setup): Promise<boolean> {
  const hostKey = generateSigningKey(`conformance-${randomBytes(4).toString('hex')}`);
  const host = new FakeHost(given.installationToken, [hostKey.jwk]);
  const running = await host.listen(given.hostPort);
  let launched: Launched | undefined;
  try {
    launched = await given.start(running.url);
    const target: Target = { extensionUrl: given.extensionUrl, issuer: running.url, hostKey, secret: given.secret };
    const loaded = await loadManifest(target);
    const problems = loaded.problems.length === 0 ? undefined : loaded.problems.join('\n      ');
    if (!report('GET /plugin.json serves a manifest that follows protocol v1', problems) || loaded.manifest === undefined) {
      return false;
    }
    const { manifest } = loaded;
    host.install({
      extensionId: manifest.id,
      version: manifest.version,
      hostPermissions: manifest.host_permissions ?? [],
      callbacks: (manifest.callbacks ?? []).map((callback) => callback.name),
    });
    let passed = true;
    for (const each of suite(target, manifest, host)) {
      const problem = await each.run().catch((error: unknown) => `could not be checked: ${String(error)}`);
      passed = report(each.name, problem) && passed;
    }
    return passed;
  } finally {
    await launched?.stop();
    await running.close();
  }
}

const given = await setup();
if (given === undefined) {
  process.stdout.write(USAGE);
  process.exitCode = 2;
} else {
  const passed = await check(given).catch((error: unknown) => {
    process.stdout.write(`FAIL  the extension could not be checked\n      ${error instanceof Error ? error.message : String(error)}\n`);
    return false;
  });
  process.stdout.write(
    passed ? '\nThe extension follows protocol v1.\n' : '\nThe extension does not follow protocol v1; fix the checks marked FAIL.\n',
  );
  process.exitCode = passed ? 0 : 1;
}
