import createClient from 'openapi-fetch';
import type { components, paths } from './schema';

export type ShellNav = components['schemas']['ShellNav'];
export type Person = components['schemas']['Person'];
export type Persona = components['schemas']['Persona'];

export class StudioApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'StudioApiError';
    this.status = status;
  }
}

export const studioApi = createClient<paths>({ baseUrl: window.location.origin });

export async function fetchShellNav(): Promise<ShellNav> {
  const { data, response } = await studioApi.GET('/api/shell/nav');
  if (data !== undefined) {
    return data;
  }
  throw new StudioApiError(response.status, `GET /api/shell/nav answered ${String(response.status)}`);
}
