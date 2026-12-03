const formType = 'application/x-www-form-urlencoded';

export const refusedMessage =
  'Nothing was sent because this add-on page asked for something outside the add-on. Tell your administrator.';
export const unansweredMessage = 'The add-on did not answer. Try again in a few minutes.';

export interface FrameRequest {
  method: 'GET' | 'POST';
  path: string;
  body: string;
}

export type FrameAnswer = { html: string } | { problem: string };

export function isFrameRequest(data: unknown): data is Record<string, unknown> {
  return typeof data === 'object' && data !== null && (data as { kind?: unknown }).kind === 'studio-ext-request';
}

function isPlainSegment(segment: string) {
  try {
    const decoded = decodeURIComponent(segment);
    return decoded !== '.' && decoded !== '..' && !/[/\\]/.test(decoded);
  } catch {
    return false;
  }
}

function readsAsWritten(path: string) {
  try {
    const url = new URL(path, window.location.origin);
    return url.origin === window.location.origin && url.pathname + url.search === path;
  } catch {
    return false;
  }
}

export function checkedRequest(data: Record<string, unknown>, extensionId: string): FrameRequest | undefined {
  const { method, path, body = '', contentType = formType } = data;
  if ((method !== 'GET' && method !== 'POST') || typeof path !== 'string' || typeof body !== 'string') {
    return undefined;
  }
  const [pathname = ''] = path.split('?', 1);
  if (
    contentType !== formType ||
    (method === 'GET' && body !== '') ||
    !readsAsWritten(path) ||
    !pathname.startsWith(`/api/ext/${extensionId}/`) ||
    !pathname.split('/').every(isPlainSegment)
  ) {
    return undefined;
  }
  return { method, path, body };
}

function explanation(body: unknown) {
  const message = typeof body === 'object' && body !== null ? (body as { message?: unknown }).message : undefined;
  return typeof message === 'string' ? message : unansweredMessage;
}

export async function send({ method, path, body }: FrameRequest): Promise<FrameAnswer> {
  try {
    const answer = await fetch(
      new URL(path, window.location.origin),
      method === 'POST' ? { method, body, headers: { 'Content-Type': formType } } : { method },
    );
    if (answer.headers.get('content-type')?.startsWith('text/html')) {
      return { html: await answer.text() };
    }
    return { problem: explanation(await answer.json().catch(() => undefined)) };
  } catch {
    return { problem: unansweredMessage };
  }
}
