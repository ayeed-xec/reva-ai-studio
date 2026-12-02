import createClient from 'openapi-fetch';
import type { components, paths } from './schema';

type Schemas = components['schemas'];

export type ShellNav = Schemas['ShellNav'];
export type Person = Schemas['Person'];
export type Persona = Schemas['Persona'];
export type SignInMethod = Schemas['SignInMethod']['method'];

export class StudioApiError extends Error {
  readonly status: number;

  constructor(status: number, message: string) {
    super(message);
    this.name = 'StudioApiError';
    this.status = status;
  }
}

export const studioApi = createClient<paths>({ baseUrl: window.location.origin });

interface Answer<T> {
  data?: T;
  error?: unknown;
  response: Response;
}

function explanation(body: unknown): string | undefined {
  if (typeof body !== 'object' || body === null) {
    return undefined;
  }
  const { message, error } = body as { message?: unknown; error?: unknown };
  if (typeof message === 'string') {
    return message;
  }
  return typeof error === 'string' ? error : undefined;
}

export function refusal(response: Response, body: unknown) {
  return new StudioApiError(
    response.status,
    explanation(body) ?? `${new URL(response.url, window.location.origin).pathname} answered ${String(response.status)}`,
  );
}

export async function answerOf<T>(request: Promise<Answer<T>>): Promise<T> {
  const { data, error, response } = await request;
  if (response.ok && data !== undefined) {
    return data;
  }
  throw refusal(response, error);
}

export async function completed(request: Promise<Answer<unknown>>): Promise<void> {
  const { error, response } = await request;
  if (!response.ok) {
    throw refusal(response, error);
  }
}

export function fetchShellNav(): Promise<ShellNav> {
  return answerOf(studioApi.GET('/api/shell/nav'));
}

export async function fetchSignInMethod(): Promise<SignInMethod> {
  return (await answerOf(studioApi.GET('/api/auth/sign-in-method'))).method;
}

export function signInLocal(username: string, password: string): Promise<void> {
  return completed(studioApi.POST('/api/auth/local/sign-in', { body: { username, password } }));
}

export function signOut(): Promise<void> {
  return completed(studioApi.POST('/api/auth/sign-out'));
}
