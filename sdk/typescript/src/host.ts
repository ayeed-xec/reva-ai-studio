import createClient, { type Client } from 'openapi-fetch';
import type { components, paths } from './hostSchema.ts';

export type HostClient = Client<paths>;
export type KvEntry = components['schemas']['KvEntry'];
export type Schedule = components['schemas']['Schedule'];
export type Problem = components['schemas']['Problem'];

const TIMEOUT_MS = 10_000;

export function createHostClient(hostUrl: string, installationToken: string): HostClient {
  return createClient<paths>({
    baseUrl: hostUrl,
    headers: { authorization: `Bearer ${installationToken}` },
    fetch: (request) => fetch(request, { signal: AbortSignal.any([request.signal, AbortSignal.timeout(TIMEOUT_MS)]) }),
  });
}
