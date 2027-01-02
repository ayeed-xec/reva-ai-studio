import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi, StudioApiError } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Priority = Schemas['Priority'];
export type Caps = Schemas['Caps'];
export type GatewaySettings = Schemas['GatewaySettings'];
export type GatewaySettingsView = Schemas['GatewaySettingsView'];
export type ModelContext = Schemas['ModelContext'];
export type LabCaps = Schemas['LabCaps'];
export type PersonalCaps = Schemas['PersonalCaps'];
export type ClassUsage = Schemas['ClassUsage'];
export type GatewayUsage = Schemas['GatewayUsage'];
export type AccessKey = Schemas['AccessKey'];
export type CreatedAccessKey = Schemas['CreatedAccessKey'];
export type AccessKeyGuide = Schemas['AccessKeyGuide'];
export type KeyLifetime = { days: number } | { until: string };
export type GatewayQueue = Schemas['GatewayQueue'];
export type GatewayModel = Schemas['GatewayModel'];
type ChatCompletionChunk = Schemas['ChatCompletionChunk'];
type GatewayFailure = Schemas['GatewayFailure'];

export const priorities: readonly Priority[] = ['live_class', 'graded_work', 'tutor', 'playground'];

export const priorityLabels: Record<Priority, string> = {
  live_class: 'Live class',
  graded_work: 'Graded work',
  tutor: 'Tutor',
  playground: 'Playground',
};

function isFailure(body: unknown): body is GatewayFailure {
  return typeof body === 'object' && body !== null && 'error' in body && typeof body.error === 'object';
}

function gatewayRefusal(status: number, body: unknown): StudioApiError {
  if (isFailure(body)) {
    return new StudioApiError(status, body.error.message);
  }
  return new StudioApiError(status, `The model gateway answered ${String(status)}.`);
}

async function modelsFrom(request: Promise<{ data?: Schemas['GatewayModelList']; error?: unknown; response: Response }>) {
  const { data, error, response } = await request;
  if (response.ok && data !== undefined) {
    return data.data;
  }
  throw gatewayRefusal(response.status, error);
}

export const modelUses: Record<GatewayModel['kind'], string> = {
  chat: 'Chat',
  embedding: 'Embeddings',
};

export const modelTiersQuery = queryOptions({
  queryKey: ['chat', 'models'],
  queryFn: () => answerOf(studioApi.GET('/api/chat/models')),
  staleTime: 60 * 1000,
});

export const playgroundLimitsQuery = queryOptions({
  queryKey: ['gateway', 'playground-limits'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/playground-limits')),
  staleTime: 60 * 1000,
});

export function researcherFirst(ids: readonly string[], researcher: readonly string[]): string[] {
  return [...ids.filter((id) => researcher.includes(id)), ...ids.filter((id) => !researcher.includes(id))];
}

export function chatModels(models: readonly GatewayModel[]): GatewayModel[] {
  return models.filter((model) => model.kind !== 'embedding');
}

export function embeddingModels(models: readonly GatewayModel[]): GatewayModel[] {
  return models.filter((model) => model.kind === 'embedding');
}

export const playgroundModelsQuery = queryOptions({
  queryKey: ['gateway', 'playground-models'],
  queryFn: () => modelsFrom(studioApi.GET('/api/gateway/v1/models')),
  staleTime: 60 * 1000,
});

export const servedModelsQuery = queryOptions({
  queryKey: ['gateway', 'models'],
  queryFn: () => modelsFrom(studioApi.GET('/api/gateway/models')),
});

export const settingsQuery = queryOptions({
  queryKey: ['gateway', 'settings'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/settings')),
});

export const labCapsQuery = queryOptions({
  queryKey: ['gateway', 'labs'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/gateway/labs'))).labs,
});

export const personalCapsQuery = queryOptions({
  queryKey: ['gateway', 'people'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/gateway/people'))).people,
});

export const directoryQuery = queryOptions({
  queryKey: ['gateway', 'directory'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/users'))).users,
});

export const queueQuery = queryOptions({
  queryKey: ['gateway', 'queue'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/queue')),
  refetchInterval: 5000,
});

export const usageQuery = queryOptions({
  queryKey: ['gateway', 'usage'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/usage')),
  refetchInterval: 30 * 1000,
});

export const accessKeysQuery = queryOptions({
  queryKey: ['gateway', 'access-keys'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/gateway/access-keys'))).keys,
});

export const accessKeyGuideQuery = queryOptions({
  queryKey: ['gateway', 'access-keys', 'guide'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/access-keys/guide')),
});

export function createAccessKey(name: string, lifetime: KeyLifetime) {
  const body = 'days' in lifetime ? { name, lifetime_days: lifetime.days } : { name, expires_on: lifetime.until };
  return answerOf(studioApi.POST('/api/gateway/access-keys', { body }));
}

export function revokeAccessKey(id: string) {
  return completed(studioApi.DELETE('/api/gateway/access-keys/{id}', { params: { path: { id } } }));
}

export function saveSettings(settings: GatewaySettings) {
  return answerOf(studioApi.PUT('/api/gateway/settings', { body: settings }));
}

export function saveLabCaps(lab: LabCaps) {
  return answerOf(
    studioApi.PUT('/api/gateway/labs/{lab}', {
      params: { path: { lab: lab.lab_id } },
      body: { priority: lab.priority, caps: lab.caps },
    }),
  );
}

export function deleteLabCaps(lab: string) {
  return completed(studioApi.DELETE('/api/gateway/labs/{lab}', { params: { path: { lab } } }));
}

export function savePersonalCaps(personal: PersonalCaps) {
  return answerOf(
    studioApi.PUT('/api/gateway/people/{user}', {
      params: { path: { user: personal.user_id } },
      body: { caps: personal.caps, reason: personal.reason },
    }),
  );
}

export function deletePersonalCaps(user: string) {
  return completed(studioApi.DELETE('/api/gateway/people/{user}', { params: { path: { user } } }));
}

export function warmUp() {
  return completed(studioApi.POST('/api/gateway/warm-up'));
}

export interface AnswerMeasures {
  queueWaitMs: number;
  maxTokens: number;
}

export interface AnswerEnd {
  reason: 'stop' | 'length';
  completionTokens: number;
}

interface AskOptions {
  onStart: (measures: AnswerMeasures) => void;
  onText: (text: string) => void;
  signal: AbortSignal;
}

function readChunk(payload: string, onText: (text: string) => void): AnswerEnd | undefined {
  const parsed: unknown = JSON.parse(payload);
  if (isFailure(parsed)) {
    throw new StudioApiError(502, parsed.error.message);
  }
  const [choice] = (parsed as ChatCompletionChunk).choices;
  if (choice === undefined) {
    return undefined;
  }
  if (choice.delta.content !== undefined) {
    onText(choice.delta.content);
  }
  if (choice.finish_reason === null) {
    return undefined;
  }
  return {
    reason: choice.finish_reason === 'length' ? 'length' : 'stop',
    completionTokens: (parsed as ChatCompletionChunk).usage?.completion_tokens ?? 0,
  };
}

function payloadOf(block: string) {
  return block
    .split('\n')
    .filter((line) => line.startsWith('data:'))
    .map((line) => line.slice('data:'.length).trimStart())
    .join('\n');
}

export async function ask(model: string, prompt: string, { onStart, onText, signal }: AskOptions): Promise<AnswerEnd> {
  const response = await fetch(new URL('/api/gateway/v1/chat/completions', window.location.origin), {
    method: 'POST',
    headers: { 'content-type': 'application/json', accept: 'text/event-stream' },
    body: JSON.stringify({ model, messages: [{ role: 'user', content: prompt }], stream: true }),
    signal,
  });
  if (!response.ok || response.body === null) {
    const body: unknown = await response.json().catch(() => undefined);
    throw gatewayRefusal(response.status, body);
  }
  onStart({
    queueWaitMs: Number(response.headers.get('x-studio-queue-wait-ms') ?? 0),
    maxTokens: Number(response.headers.get('x-studio-max-tokens') ?? 0),
  });
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = '';
  let end: AnswerEnd | undefined;
  for (;;) {
    const { value, done } = await reader.read();
    if (done) {
      throw new StudioApiError(502, 'The answer stopped before it was finished. Run it again.');
    }
    buffer += value.replaceAll('\r\n', '\n');
    let boundary = buffer.indexOf('\n\n');
    while (boundary !== -1) {
      const payload = payloadOf(buffer.slice(0, boundary));
      buffer = buffer.slice(boundary + 2);
      if (payload === '[DONE]' && end !== undefined) {
        await reader.cancel();
        return end;
      }
      if (payload !== '' && payload !== '[DONE]') {
        end = readChunk(payload, onText) ?? end;
      }
      boundary = buffer.indexOf('\n\n');
    }
  }
}

export const labChoicesQuery = queryOptions({
  queryKey: ['gateway', 'lab-choices'],
  queryFn: async () =>
    (await answerOf(studioApi.GET('/api/labs/labs'))).labs.map(({ slug, title }) => ({ slug, title })),
});
