import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { createServer, type AddressInfo } from 'node:net';
import { setTimeout as delay } from 'node:timers/promises';

const STARTUP_SECONDS = 30;

export interface Launched {
  stop(): Promise<void>;
}

export async function freePort(): Promise<number> {
  const server = createServer();
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const { port } = server.address() as AddressInfo;
  server.close();
  await once(server, 'close');
  return port;
}

async function answers(url: string): Promise<boolean> {
  try {
    return (await fetch(url, { signal: AbortSignal.timeout(1000) })).ok;
  } catch {
    return false;
  }
}

export async function launch(command: string, environment: Readonly<Record<string, string>>, healthUrl: string): Promise<Launched> {
  const child = spawn(command, {
    shell: true,
    detached: true,
    cwd: process.env.INIT_CWD ?? process.cwd(),
    env: { ...process.env, ...environment },
    stdio: ['ignore', 'pipe', 'pipe'],
  });
  child.stdout.pipe(process.stderr);
  child.stderr.pipe(process.stderr);
  const exited = once(child, 'exit');
  const group = child.pid;
  const stop = async () => {
    if (child.exitCode !== null || child.signalCode !== null || group === undefined) {
      return;
    }
    process.kill(-group, 'SIGTERM');
    const forced = delay(5000).then(() => {
      process.kill(-group, 'SIGKILL');
    });
    await Promise.race([exited, forced]);
  };
  for (let attempt = 0; attempt < STARTUP_SECONDS * 5; attempt += 1) {
    if (child.exitCode !== null) {
      throw new Error(`the extension exited with code ${String(child.exitCode)} before ${healthUrl} answered`);
    }
    if (await answers(healthUrl)) {
      return { stop };
    }
    await delay(200);
  }
  await stop();
  throw new Error(`${healthUrl} did not answer 200 within ${String(STARTUP_SECONDS)} seconds`);
}
