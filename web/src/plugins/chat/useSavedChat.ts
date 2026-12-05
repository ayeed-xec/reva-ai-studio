import { useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import {
  conversationQuery,
  conversationsQuery,
  saveConversation,
  startConversation,
  type ChatConversationForm,
  type SavedChatTurn,
} from './api';
import type { Turn } from './useChat';

function answered(turn: Turn) {
  return turn.status === 'complete' || turn.status === 'cut_short';
}

export function savedTurn(turn: Turn): SavedChatTurn | undefined {
  if (turn.status === 'streaming') {
    return undefined;
  }
  return {
    model: turn.model,
    question: turn.question,
    answer: turn.answer,
    status: turn.status,
    ...(turn.failure === undefined ? {} : { failure: turn.failure }),
    attachments: [...turn.attachments],
  };
}

export function turnOf(saved: SavedChatTurn): Turn {
  return {
    model: saved.model,
    question: saved.question,
    answer: saved.answer,
    status: saved.status,
    ...(saved.failure === undefined ? {} : { failure: saved.failure }),
    attachments: saved.attachments ?? [],
  };
}

export function useSavedChat(turns: readonly Turn[], model: string) {
  const client = useQueryClient();
  const [id, setId] = useState<string>();
  const [failure, setFailure] = useState<string>();
  const current = useRef<string | undefined>(undefined);
  const savedLength = useRef(0);
  const queue = useRef<Promise<void>>(Promise.resolve());

  useEffect(() => {
    if (turns.length === 0 || turns.length === savedLength.current || !turns.some(answered)) {
      return;
    }
    const kept = turns.map(savedTurn).filter((turn): turn is SavedChatTurn => turn !== undefined);
    if (kept.length !== turns.length) {
      return;
    }
    savedLength.current = kept.length;
    const form: ChatConversationForm = { model, turns: kept };
    queue.current = queue.current.then(async () => {
      try {
        const saved =
          current.current === undefined ? await startConversation(form) : await saveConversation(current.current, form);
        current.current = saved.id;
        setId(saved.id);
        setFailure(undefined);
        client.setQueryData(conversationQuery(saved.id).queryKey, saved);
        await client.invalidateQueries({ queryKey: conversationsQuery.queryKey, exact: true });
      } catch (error) {
        setFailure(error instanceof Error ? error.message : 'This chat could not be saved.');
      }
    });
  }, [turns, model, client]);

  return {
    id,
    failure,
    reset: (next?: { id: string; length: number }) => {
      current.current = next?.id;
      savedLength.current = next?.length ?? 0;
      setId(next?.id);
      setFailure(undefined);
    },
  };
}
