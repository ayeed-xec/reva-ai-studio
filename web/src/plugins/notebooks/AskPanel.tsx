import { useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState } from 'react';
import { StudioApiError } from '../../api/client';
import { askClassModel, askModelsQuery, type AskRequest } from './api';

export interface AskReply {
  request: AskRequest;
  answer: string;
  done: boolean;
  problem: string | null;
}

export function useAsk(title: string) {
  const queryClient = useQueryClient();
  const [reply, setReply] = useState<AskReply | null>(null);
  const running = useRef<AbortController | null>(null);

  useEffect(
    () => () => {
      running.current?.abort();
    },
    [],
  );

  const ask = useCallback(
    (request: AskRequest) => {
      running.current?.abort();
      const stop = new AbortController();
      running.current = stop;
      setReply({ request, answer: '', done: false, problem: null });
      const update = (change: (current: AskReply) => AskReply) => {
        if (!stop.signal.aborted) {
          setReply((current) => (current === null ? current : change(current)));
        }
      };
      queryClient
        .query(askModelsQuery)
        .then((list) => {
          const model = list.models.at(0)?.id;
          if (model === undefined) {
            throw new StudioApiError(409, 'No class model is available to you right now.');
          }
          return askClassModel(
            model,
            title,
            request,
            (text) => {
              update((current) => ({ ...current, answer: current.answer + text }));
            },
            stop.signal,
          );
        })
        .then(
        () => {
          update((current) => ({ ...current, done: true }));
        },
        (error: unknown) => {
          const problem = error instanceof StudioApiError ? error.message : 'The class model could not answer. Try again.';
          update((current) => ({ ...current, done: true, problem }));
        },
      );
    },
    [queryClient, title],
  );

  return { reply, ask };
}

export function AskPanel({ reply }: { reply: AskReply | null }) {
  if (reply === null) {
    return (
      <p className="text-sm text-muted">
        When a cell stops with an error, press Explain this error or Hint under it. The class model sees only that cell
        and its error, never the lab&apos;s checks or solution.
      </p>
    );
  }
  const { request } = reply;
  return (
    <div className="flex flex-col gap-3 text-sm">
      <p className="text-muted">
        {request.mode === 'explain' ? 'Explaining' : 'A hint for'} {request.error.ename}: {request.error.evalue}
      </p>
      <div aria-live="polite" aria-busy={!reply.done} className="whitespace-pre-wrap text-text">
        {reply.answer === '' && !reply.done ? 'Thinking…' : reply.answer}
      </div>
      {reply.problem === null ? null : (
        <p role="alert" className="rounded-box bg-err-bg px-3 py-2 text-err">
          {reply.problem}
        </p>
      )}
    </div>
  );
}
