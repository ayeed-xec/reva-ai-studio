import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { playgroundLimitsQuery } from './api';
import { modelName } from './modelName';
import { usePlayground, type Run } from './usePlayground';

const WORDS_PER_TOKEN = 0.75;

function seconds(milliseconds: number) {
  return `${String(Math.round(milliseconds / 1000))} s`;
}

function words(tokens: number) {
  return String(Math.round(tokens * WORDS_PER_TOKEN));
}

function progressText(run: Run): string | undefined {
  switch (run.status) {
    case 'waiting':
      return 'Waiting for the model. Live classes and graded work go first.';
    case 'streaming':
      return 'Writing the answer';
    case 'stopped':
      return 'You stopped this answer.';
    case 'cut_short':
      return `The answer reached the length limit of about ${words(run.measures?.maxTokens ?? 0)} words and was cut short.`;
    case 'idle':
    case 'complete':
    case 'failed':
      return undefined;
  }
}

function Measures({ run }: { run: Run }) {
  if (run.measures === undefined) {
    return null;
  }
  const facts = [
    run.measures.queueWaitMs < 500
      ? 'Answered without waiting'
      : `Waited ${seconds(run.measures.queueWaitMs)} for the model (others were ahead of you)`,
    run.firstTextMs === undefined ? undefined : `first text after ${seconds(run.firstTextMs)}`,
    run.end === undefined
      ? `answer limited to about ${words(run.measures.maxTokens)} words`
      : `about ${words(run.end.completionTokens)} of ${words(run.measures.maxTokens)} words`,
  ].filter((fact) => fact !== undefined);
  return <p className="text-xs text-muted">{facts.join(' · ')}</p>;
}

function Answer({ run }: { run: Run }) {
  if (run.status === 'idle') {
    return <p className="text-sm text-muted">Type a question below and press Run. The answer appears here as it is written.</p>;
  }
  const progress = progressText(run);
  return (
    <div className="flex flex-col gap-2" aria-live="polite">
      {run.answer === '' ? null : <p className="text-sm whitespace-pre-wrap text-text">{run.answer}</p>}
      {run.status === 'failed' ? (
        <p role="alert" className="text-sm font-medium text-err">
          {run.failure}
        </p>
      ) : null}
      {progress === undefined ? null : <p className="text-xs text-muted">{progress}</p>}
      <Measures run={run} />
    </div>
  );
}

function Limits() {
  const limits = useQuery(playgroundLimitsQuery);
  if (limits.data === undefined) {
    return null;
  }
  const { prompt_tokens: prompt, completion_tokens: answer } = limits.data.caps;
  return (
    <p className="text-xs text-muted">
      {`Prompts up to ${prompt.toLocaleString('en-IN')} tokens, answers up to ${answer.toLocaleString('en-IN')} tokens${limits.data.personal ? ', set for you by an administrator' : ''}.`}
    </p>
  );
}

export function Playground({ models }: { models: readonly string[] }) {
  const [model, setModel] = useState(models[0] ?? '');
  const [prompt, setPrompt] = useState('');
  const playground = usePlayground();

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const text = prompt.trim();
    if (text === '' || playground.running) {
      return;
    }
    playground.start(model, text);
  }

  return (
    <div className="flex flex-col gap-4">
      <form aria-label="Run a prompt" onSubmit={submit} className="flex flex-col gap-3">
        {models.length > 1 ? (
          <Field label="Choose a model">
            {(control) => (
              <Select
                {...control}
                value={model}
                options={models.map((id) => ({ value: id, label: modelName(id) }))}
                onChange={(event) => {
                  setModel(event.target.value);
                }}
              />
            )}
          </Field>
        ) : null}
        <Field
          label="Prompt"
          hint={`Sent to ${models.length === 1 ? 'the class model' : modelName(model)}.`}
        >
          {(control) => (
            <TextArea
              {...control}
              value={prompt}
              onChange={(event) => {
                setPrompt(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex flex-wrap items-center gap-2">
          <Button type="submit" variant="primary" disabled={playground.running || prompt.trim() === ''}>
            Run
          </Button>
          {playground.running ? <Button onClick={playground.stop}>Stop answer</Button> : null}
          <Limits />
        </div>
      </form>
      <Panel title="Answer">
        <Answer run={playground.run} />
      </Panel>
    </div>
  );
}
