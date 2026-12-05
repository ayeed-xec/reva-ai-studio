import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi, StudioApiError } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type ChatMessage = Schemas['ChatMessage'];
export type ChatDone = Schemas['ChatDone'];
export type ChatModel = Schemas['ChatModel'];
export type ChatAttachment = Schemas['ChatAttachment'];
type ChatToken = Schemas['ChatToken'];
type ChatFailure = Schemas['ChatFailure'];

export const classModelsQuery = queryOptions({
  queryKey: ['chat', 'models'],
  queryFn: () => answerOf(studioApi.GET('/api/chat/models')),
  staleTime: 60 * 1000,
});

export const chatModelsQuery = queryOptions({
  ...classModelsQuery,
  select: (list) => list.models,
});

interface StreamOptions {
  onToken: (text: string) => void;
  signal: AbortSignal;
}

function readEvent(block: string, onToken: (text: string) => void): ChatDone | undefined {
  let name = 'message';
  const data: string[] = [];
  for (const line of block.split('\n')) {
    if (line.startsWith('event:')) {
      name = line.slice('event:'.length).trim();
    } else if (line.startsWith('data:')) {
      data.push(line.slice('data:'.length).trimStart());
    }
  }
  const payload = data.join('\n');
  switch (name) {
    case 'token':
      onToken((JSON.parse(payload) as ChatToken).text);
      return undefined;
    case 'done':
      return JSON.parse(payload) as ChatDone;
    case 'error':
      throw new StudioApiError(502, (JSON.parse(payload) as ChatFailure).message);
    default:
      return undefined;
  }
}

export async function streamAnswer(
  model: string,
  messages: readonly ChatMessage[],
  { onToken, signal }: StreamOptions,
): Promise<ChatDone> {
  const response = await fetch(new URL('/api/chat/completions', window.location.origin), {
    method: 'POST',
    headers: { 'content-type': 'application/json', accept: 'text/event-stream' },
    body: JSON.stringify({ model, messages }),
    signal,
  });
  if (!response.ok || response.body === null) {
    const body: unknown = await response.json().catch(() => undefined);
    throw refusal(response, body);
  }
  const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
  let buffer = '';
  for (;;) {
    const { value, done } = await reader.read();
    if (done) {
      throw new StudioApiError(502, 'The answer stopped before it was finished.');
    }
    buffer += value.replaceAll('\r\n', '\n');
    let end = buffer.indexOf('\n\n');
    while (end !== -1) {
      const finished = readEvent(buffer.slice(0, end), onToken);
      if (finished !== undefined) {
        await reader.cancel();
        return finished;
      }
      buffer = buffer.slice(end + 2);
      end = buffer.indexOf('\n\n');
    }
  }
}

export const attachmentTypes = '.pdf,.png,.jpg,.jpeg,.webp,.xlsx,.csv,.pptx';

export async function uploadAttachment(file: File): Promise<ChatAttachment> {
  const url = new URL('/api/chat/attachments', window.location.origin);
  url.searchParams.set('name', file.name);
  const response = await fetch(url, {
    method: 'POST',
    headers: { 'content-type': 'application/octet-stream' },
    body: file,
  });
  const body: unknown = await response.json().catch(() => undefined);
  if (!response.ok) {
    throw refusal(response, body);
  }
  return body as ChatAttachment;
}

export type ChatConversation = Schemas['ChatConversation'];
export type ChatConversationSummary = Schemas['ChatConversationSummary'];
export type ChatConversationForm = Schemas['ChatConversationForm'];
export type SavedChatTurn = Schemas['SavedChatTurn'];
export type ChatTeachingMode = Schemas['ChatTeachingMode'];

export const chatTeachingQuery = queryOptions({
  queryKey: ['chat', 'teaching'],
  queryFn: () => answerOf(studioApi.GET('/api/chat/teaching')),
  staleTime: 60 * 1000,
});

export const conversationsQuery = queryOptions({
  queryKey: ['chat', 'conversations'],
  queryFn: () => answerOf(studioApi.GET('/api/chat/conversations')),
  select: (list) => list.conversations,
});

export function conversationQuery(id: string) {
  return queryOptions({
    queryKey: ['chat', 'conversations', id],
    queryFn: () => answerOf(studioApi.GET('/api/chat/conversations/{id}', { params: { path: { id } } })),
    staleTime: Infinity,
  });
}

export function startConversation(form: ChatConversationForm) {
  return answerOf(studioApi.POST('/api/chat/conversations', { body: form }));
}

export function saveConversation(id: string, form: ChatConversationForm) {
  return answerOf(studioApi.PUT('/api/chat/conversations/{id}', { params: { path: { id } }, body: form }));
}

export function forgetConversation(id: string) {
  return completed(studioApi.DELETE('/api/chat/conversations/{id}', { params: { path: { id } } }));
}
