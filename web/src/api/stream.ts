import { refusal, StudioApiError } from './client';
import type { components } from './schema';

type ChatMessage = components['schemas']['ChatMessage'];
type ChatDone = components['schemas']['ChatDone'];
type ChatToken = components['schemas']['ChatToken'];
type ChatFailure = components['schemas']['ChatFailure'];
type ChatCompaction = components['schemas']['ChatCompaction'];

interface StreamOptions {
  onToken: (text: string) => void;
  onCompacted?: (compaction: ChatCompaction) => void;
  conversation?: string | undefined;
  signal: AbortSignal;
}

function readEvent(block: string, { onToken, onCompacted }: StreamOptions): ChatDone | undefined {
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
    case 'compacted':
      onCompacted?.(JSON.parse(payload) as ChatCompaction);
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
  options: StreamOptions,
): Promise<ChatDone> {
  const { conversation, signal } = options;
  const response = await fetch(new URL('/api/chat/completions', window.location.origin), {
    method: 'POST',
    headers: { 'content-type': 'application/json', accept: 'text/event-stream' },
    body: JSON.stringify({ model, messages, ...(conversation === undefined ? {} : { conversation_id: conversation }) }),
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
      const finished = readEvent(buffer.slice(0, end), options);
      if (finished !== undefined) {
        await reader.cancel();
        return finished;
      }
      buffer = buffer.slice(end + 2);
      end = buffer.indexOf('\n\n');
    }
  }
}
