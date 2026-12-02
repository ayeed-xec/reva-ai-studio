import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { usePlayground, type Run } from './usePlayground';

function seconds(milliseconds: number) {
  return `${(milliseconds / 1000).toFixed(1)} s`;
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
      return `The answer reached the ${String(run.measures?.maxTokens ?? 0)}-token limit and was cut short.`;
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
    `Waited ${seconds(run.measures.queueWaitMs)} in the queue`,
    run.firstTextMs === undefined ? undefined : `first text after ${seconds(run.firstTextMs)}`,
    run.end === undefined
      ? `answer limited to ${String(run.measures.maxTokens)} tokens`
      : `${String(run.end.completionTokens)} of ${String(run.measures.maxTokens)} tokens`,
  ].filter((fact) => fact !== undefined);
  return <p className="text-xs text-muted">{facts.join(' · ')}</p>;
}

function Answer({ run }: { run: Run }) {
  if (run.status === 'idle') {
    return <p className="text-sm text-muted">Run a prompt to see the answer here, word by word as it is written.</p>;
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
          <Field label="Model">
            {(control) => (
              <Select
                {...control}
                value={model}
                options={models.map((id) => ({ value: id, label: id }))}
                onChange={(event) => {
                  setModel(event.target.value);
                }}
              />
            )}
          </Field>
        ) : null}
        <Field label="Prompt" hint={`Sent to ${model} with the playground caps.`}>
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
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={playground.running || prompt.trim() === ''}>
            Run
          </Button>
          {playground.running ? <Button onClick={playground.stop}>Stop answer</Button> : null}
        </div>
      </form>
      <Panel title="Answer">
        <Answer run={playground.run} />
      </Panel>
    </div>
  );
}
