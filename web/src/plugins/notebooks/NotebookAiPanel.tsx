import { queryOptions, useMutation, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { Button } from '../../ui/Button';

type Action = components['schemas']['NotebookAiAction'];
type Reply = components['schemas']['NotebookAiReply'];

const ACTIONS: readonly { action: Action; label: string }[] = [
  { action: 'explain', label: 'Explain' },
  { action: 'hint', label: 'Hint' },
  { action: 'write_code', label: 'Write code' },
  { action: 'check', label: 'Check' },
  { action: 'fix_error', label: 'Fix error' },
];

export function notebookAiHelpQuery(experiment: string | null, lab?: string) {
  return queryOptions({
    queryKey: ['chat', 'notebook-ai', 'help', experiment, lab],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/chat/notebook-ai/help', {
          params: { query: helpQuery(experiment, lab) },
        }),
      ),
    retry: false,
  });
}

function helpQuery(experiment: string | null, lab?: string) {
  if (experiment === null) return {};
  return lab === undefined ? { experiment } : { experiment, lab };
}

export interface CellTotals {
  aiWritten: number;
  total: number;
}

interface NotebookAiPanelProps {
  experiment: string | null;
  lab?: string;
  code: () => string;
  lastError: string | null;
  accept: (code: string, mark: boolean) => Promise<boolean>;
  count: () => CellTotals | null;
}

export function NotebookAiPanel({ experiment, lab, code, lastError, accept, count }: NotebookAiPanelProps) {
  const help = useQuery(notebookAiHelpQuery(experiment, lab));
  const [reply, setReply] = useState<Reply | null>(null);
  const [rejected, setRejected] = useState(false);
  const [questions, setQuestions] = useState<string[]>([]);
  const [answers, setAnswers] = useState<string[]>([]);
  const [notice, setNotice] = useState<string | null>(null);

  const ask = useMutation({
    mutationFn: (action: Action) =>
      answerOf(
        studioApi.POST('/api/chat/notebook-ai/ask', {
          body: { action, experiment_id: experiment, lab_id: lab ?? null, code: code(), error: lastError },
        }),
      ),
    onMutate: () => {
      setReply(null);
      setRejected(false);
      setNotice(null);
    },
    onSuccess: setReply,
  });

  const saveAnswers = useMutation({
    mutationFn: () =>
      completed(
        studioApi.POST('/api/chat/notebook-ai/answers', {
          body: {
            experiment_id: experiment ?? '',
            answers: questions.map((question, index) => ({ question, answer: answers[index] ?? '' })),
          },
        }),
      ),
    onSuccess: () => {
      setQuestions([]);
      setAnswers([]);
      setNotice('Your answers are saved for your mentor.');
    },
  });

  const level = help.data?.help;
  const allowed = new Set(help.data?.actions ?? []);
  const mark = help.data?.mark_ai_cells ?? true;

  async function onAccept(suggestion: string) {
    const placed = await accept(suggestion, mark);
    if (!placed) {
      setNotice('The suggestion could not be placed. Open the notebook and try again.');
      return;
    }
    setReply(null);
    setNotice('The code is in a new cell below. It has not run; run it when you are ready.');
    if (experiment === null) {
      return;
    }
    await completed(
      studioApi.POST('/api/chat/notebook-ai/experiments/{experiment}/accepted', { params: { path: { experiment } } }),
    ).catch(() => undefined);
    const totals = count();
    if (totals !== null) {
      await completed(
        studioApi.PUT('/api/chat/notebook-ai/experiments/{experiment}/cells', {
          params: { path: { experiment } },
          body: { ai_written: totals.aiWritten, total: totals.total },
        }),
      ).catch(() => undefined);
    }
    const asked = await answerOf(
      studioApi.POST('/api/chat/notebook-ai/questions', { body: { experiment_id: experiment, code: suggestion } }),
    ).catch(() => null);
    if (asked?.state === 'answered' && (asked.questions ?? []).length > 0) {
      setQuestions(asked.questions ?? []);
      setAnswers((asked.questions ?? []).map(() => ''));
    }
  }

  return (
    <div className="flex flex-col gap-3 text-sm">
      {level === 'off' ? (
        <p role="status" className="text-muted">
          Your mentor has turned off AI help for this experiment.
        </p>
      ) : null}
      {level === 'hints' ? (
        <p className="text-muted">This experiment allows hints and explanations only, not code.</p>
      ) : null}
      <div role="group" aria-label="AI actions" className="flex flex-wrap gap-2">
        {ACTIONS.map(({ action, label }) => (
          <Button
            key={action}
            disabled={!allowed.has(action) || ask.isPending || (action === 'fix_error' && lastError === null)}
            onClick={() => {
              ask.mutate(action);
            }}
          >
            {label}
          </Button>
        ))}
      </div>
      <p className="text-xs text-muted">
        The AI sees the experiment instructions, your current cell and your last error, never the solution or the
        checks. Nothing it suggests runs by itself.
      </p>
      {ask.isPending ? <p aria-live="polite">Thinking…</p> : null}
      {ask.error === null ? null : (
        <p role="alert" className="rounded-box bg-err-bg px-3 py-2 text-err">
          {ask.error.message}
        </p>
      )}
      {reply?.state === 'busy' ? (
        <p role="status" className="rounded-box border border-line px-3 py-2">
          The AI is busy. You are number {reply.position} in the queue; try again in a moment.
        </p>
      ) : null}
      {reply?.state === 'answered' ? (
        <div className="flex flex-col gap-2">
          <div aria-live="polite" className="whitespace-pre-wrap text-text">
            {reply.answer}
          </div>
          {reply.suggestion === null || reply.suggestion === undefined || rejected ? null : (
            <section aria-label="Suggested code" className="flex flex-col gap-2">
              <pre className="overflow-x-auto rounded-box border border-line p-2 text-xs">{reply.suggestion}</pre>
              <div className="flex gap-2">
                <Button
                  variant="primary"
                  onClick={() => {
                    void onAccept(reply.suggestion ?? '');
                  }}
                >
                  Accept
                </Button>
                <Button
                  onClick={() => {
                    setRejected(true);
                  }}
                >
                  Reject
                </Button>
              </div>
            </section>
          )}
        </div>
      ) : null}
      {notice === null ? null : <p role="status">{notice}</p>}
      {questions.length === 0 ? null : (
        <form
          aria-label="Check your understanding"
          className="flex flex-col gap-2"
          onSubmit={(event) => {
            event.preventDefault();
            saveAnswers.mutate();
          }}
        >
          <h3 className="text-xs font-semibold uppercase tracking-wide text-muted">Check your understanding</h3>
          {questions.map((question, index) => (
            <label key={question} className="flex flex-col gap-1">
              <span>{question}</span>
              <textarea
                className="rounded-box border border-line p-2"
                value={answers[index] ?? ''}
                onChange={(event) => {
                  const next = [...answers];
                  next[index] = event.target.value;
                  setAnswers(next);
                }}
              />
            </label>
          ))}
          <Button type="submit" variant="primary" disabled={saveAnswers.isPending}>
            Save answers
          </Button>
        </form>
      )}
    </div>
  );
}
