import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type ChatMessage = Schemas['ChatMessage'];
export type ChatDone = Schemas['ChatDone'];
export type ChatModel = Schemas['ChatModel'];
export type ChatAttachment = Schemas['ChatAttachment'];
export type ChatCompaction = Schemas['ChatCompaction'];

export const classModelsQuery = queryOptions({
  queryKey: ['chat', 'models'],
  queryFn: () => answerOf(studioApi.GET('/api/chat/models')),
  refetchInterval: 15 * 1000,
});

export const chatModelsQuery = queryOptions({
  ...classModelsQuery,
  select: (list) => list.models,
});

export { streamAnswer } from '../../api/stream';

export const attachmentTypes = '.pdf,.docx,.png,.jpg,.jpeg,.webp,.gif,.xlsx,.csv,.pptx';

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
