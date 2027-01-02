import { useRef, useState } from 'react';
import { streamAnswer, type ChatAttachment, type ChatCompaction, type ChatMessage } from './api';

export type TurnStatus = 'streaming' | 'complete' | 'cut_short' | 'stopped' | 'failed';

export interface Turn {
  model: string;
  question: string;
  attachments: readonly ChatAttachment[];
  answer: string;
  status: TurnStatus;
  failure?: string;
}

export function answered(turn: Turn) {
  return turn.status === 'complete' || turn.status === 'cut_short';
}

function history(turns: readonly Turn[]): ChatMessage[] {
  return turns
    .filter(answered)
    .flatMap((turn) => [
      { role: 'user', content: turn.question, attachments: turn.attachments.map((attachment) => attachment.id) },
      { role: 'assistant', content: turn.answer },
    ]);
}

export function useChat(model: string) {
  const [turns, setTurns] = useState<readonly Turn[]>([]);
  const [compaction, setCompaction] = useState<ChatCompaction>();
  const controller = useRef<AbortController | null>(null);

  function updateLast(change: (turn: Turn) => Turn) {
    setTurns((current) => current.map((turn, index) => (index === current.length - 1 ? change(turn) : turn)));
  }

  async function ask(
    earlier: readonly Turn[],
    question: string,
    attachments: readonly ChatAttachment[],
    conversation: string | undefined,
  ) {
    const abort = new AbortController();
    controller.current = abort;
    const messages: ChatMessage[] = [
      ...history(earlier),
      { role: 'user', content: question, attachments: attachments.map((attachment) => attachment.id) },
    ];
    setTurns([...earlier, { model, question, attachments, answer: '', status: 'streaming' }]);
    try {
      const done = await streamAnswer(model, messages, {
        signal: abort.signal,
        conversation,
        onCompacted: setCompaction,
        onToken: (text) => {
          updateLast((turn) => ({ ...turn, answer: turn.answer + text }));
        },
      });
      updateLast((turn) => ({ ...turn, status: done.reason === 'length' ? 'cut_short' : 'complete' }));
    } catch (error) {
      if (abort.signal.aborted) {
        updateLast((turn) => ({ ...turn, status: 'stopped' }));
      } else {
        const failure =
          error instanceof Error && !(error instanceof TypeError)
            ? error.message
            : 'The studio could not be reached. Check your connection, then ask again.';
        updateLast((turn) => ({ ...turn, status: 'failed', failure }));
      }
    } finally {
      controller.current = null;
    }
  }

  return {
    turns,
    compaction,
    answering: turns.at(-1)?.status === 'streaming',
    ask: (question: string, attachments: readonly ChatAttachment[] = [], conversation?: string) => {
      void ask(turns, question, attachments, conversation);
    },
    askAgain: (conversation?: string) => {
      const last = turns.at(-1);
      if (last !== undefined) {
        void ask(turns.slice(0, -1), last.question, last.attachments, conversation);
      }
    },
    stop: () => {
      controller.current?.abort();
    },
    clear: () => {
      setTurns([]);
      setCompaction(undefined);
    },
    load: (saved: readonly Turn[], summary?: ChatCompaction) => {
      controller.current?.abort();
      setTurns(saved);
      setCompaction(summary);
    },
  };
}
