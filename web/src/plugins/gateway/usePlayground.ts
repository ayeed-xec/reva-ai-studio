import { useRef, useState } from 'react';
import { ask, type AnswerEnd, type AnswerMeasures } from './api';

export type RunStatus = 'idle' | 'waiting' | 'streaming' | 'complete' | 'cut_short' | 'stopped' | 'failed';

export interface Run {
  status: RunStatus;
  answer: string;
  measures?: AnswerMeasures;
  firstTextMs?: number;
  end?: AnswerEnd;
  failure?: string;
}

const idle: Run = { status: 'idle', answer: '' };

export function usePlayground() {
  const [run, setRun] = useState<Run>(idle);
  const controller = useRef<AbortController | null>(null);

  async function start(model: string, prompt: string) {
    const abort = new AbortController();
    controller.current = abort;
    const startedAt = performance.now();
    setRun({ status: 'waiting', answer: '' });
    try {
      const end = await ask(model, prompt, {
        signal: abort.signal,
        onStart: (measures) => {
          setRun((current) => ({ ...current, status: 'streaming', measures }));
        },
        onText: (text) => {
          setRun((current) => ({
            ...current,
            answer: current.answer + text,
            firstTextMs: current.firstTextMs ?? Math.round(performance.now() - startedAt),
          }));
        },
      });
      setRun((current) => ({ ...current, status: end.reason === 'length' ? 'cut_short' : 'complete', end }));
    } catch (error) {
      if (abort.signal.aborted) {
        setRun((current) => ({ ...current, status: 'stopped' }));
      } else {
        const failure = error instanceof Error ? error.message : 'The answer could not be fetched.';
        setRun((current) => ({ ...current, status: 'failed', failure }));
      }
    } finally {
      controller.current = null;
    }
  }

  return {
    run,
    running: run.status === 'waiting' || run.status === 'streaming',
    start: (model: string, prompt: string) => {
      void start(model, prompt);
    },
    stop: () => {
      controller.current?.abort();
    },
  };
}
