import { useRef, useState } from 'react';
import { streamAnswer, type ChatAttachment, type ChatMessage } from './api';

export type TurnStatus = 'streaming' | 'complete' | 'cut_short' | 'stopped' | 'failed';

export interface Turn {
  model: string;
  question: string;
  attachments: readonly ChatAttachment[];
  answer: string;
  status: TurnStatus;
  failure?: string;
}

function history(turns: readonly Turn[]): ChatMessage[] {
  return turns
    .filter((turn) => turn.status === 'complete' || turn.status === 'cut_short')
    .flatMap((turn) => [
      { role: 'user', content: turn.question, attachments: turn.attachments.map((attachment) => attachment.id) },
      { role: 'assistant', content: turn.answer },
    ]);
}

export function useChat(model: string) {
  const [turns, setTurns] = useState<readonly Turn[]>([]);
  const controller = useRef<AbortController | null>(null);

  function updateLast(change: (turn: Turn) => Turn) {
    setTurns((current) => current.map((turn, index) => (index === current.length - 1 ? change(turn) : turn)));
  }

  async function ask(question: string, attachments: readonly ChatAttachment[]) {
    const abort = new AbortController();
    controller.current = abort;
    const messages: ChatMessage[] = [
      ...history(turns),
      { role: 'user', content: question, attachments: attachments.map((attachment) => attachment.id) },
    ];
    setTurns((current) => [...current, { model, question, attachments, answer: '', status: 'streaming' }]);
    try {
      const done = await streamAnswer(model, messages, {
        signal: abort.signal,
        onToken: (text) => {
          updateLast((turn) => ({ ...turn, answer: turn.answer + text }));
        },
      });
      updateLast((turn) => ({ ...turn, status: done.reason === 'length' ? 'cut_short' : 'complete' }));
    } catch (error) {
      if (abort.signal.aborted) {
        updateLast((turn) => ({ ...turn, status: 'stopped' }));
      } else {
        const failure = error instanceof Error ? error.message : 'The answer could not be fetched.';
        updateLast((turn) => ({ ...turn, status: 'failed', failure }));
      }
    } finally {
      controller.current = null;
    }
  }

  return {
    turns,
    answering: turns.at(-1)?.status === 'streaming',
    ask: (question: string, attachments: readonly ChatAttachment[] = []) => {
      void ask(question, attachments);
    },
    stop: () => {
      controller.current?.abort();
    },
    clear: () => {
      setTurns([]);
    },
    load: (saved: readonly Turn[]) => {
      controller.current?.abort();
      setTurns(saved);
    },
  };
}
