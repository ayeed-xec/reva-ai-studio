import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { CLASS_MODEL, modelName } from './modelName';
import { useChat, type Turn } from './useChat';

const statusText: Record<Exclude<Turn['status'], 'complete' | 'failed'>, string> = {
  streaming: 'Writing the answer',
  cut_short: 'The answer reached the length limit and was cut short.',
  stopped: 'You stopped this answer.',
};

const starters = ['Explain gradient descent in simple words', 'What is overfitting and how do I spot it?'];

function TurnView({ turn, who }: { turn: Turn; who: string }) {
  return (
    <li className="flex flex-col gap-2 border-b border-line px-4 py-3 last:border-b-0">
      <p className="text-xs font-semibold text-muted">You</p>
      <p className="text-sm whitespace-pre-wrap text-ink">{turn.question}</p>
      <p className="text-xs font-semibold text-muted">{who}</p>
      {turn.answer === '' ? null : <p className="text-sm whitespace-pre-wrap text-text">{turn.answer}</p>}
      {turn.status === 'failed' ? (
        <p role="alert" className="text-sm font-medium text-err">
          {turn.failure}
        </p>
      ) : null}
      {turn.status === 'complete' || turn.status === 'failed' ? null : (
        <p className="text-xs text-muted">{statusText[turn.status]}</p>
      )}
    </li>
  );
}

export function Conversation({ models }: { models: readonly string[] }) {
  const [model, setModel] = useState(models[0] ?? '');
  const [draft, setDraft] = useState('');
  const chat = useChat(model);
  const who = models.length === 1 ? CLASS_MODEL : modelName(model);

  function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const question = draft.trim();
    if (question === '' || chat.answering) {
      return;
    }
    chat.ask(question);
    setDraft('');
  }

  return (
    <div className="flex flex-col gap-4">
      <Panel title="Conversation" flush>
        {chat.turns.length === 0 ? (
          <div className="p-4">
            <EmptyState
              title="Start a conversation"
              detail="Type a question below and press Send, or pick one of these. The model sees the whole conversation. You do not need an access key; the studio signs you in."
              action={starters.map((starter) => (
                <Button
                  key={starter}
                  onClick={() => {
                    setDraft(starter);
                  }}
                >
                  {starter}
                </Button>
              ))}
            />
          </div>
        ) : (
          <ol aria-label="Conversation" aria-live="polite">
            {chat.turns.map((turn, index) => (
              <TurnView key={index} turn={turn} who={who} />
            ))}
          </ol>
        )}
      </Panel>
      <form aria-label="Send a message" onSubmit={send} className="flex flex-col gap-3">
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
        <Field label="Message" hint={`Answers come from ${models.length === 1 ? 'the class model' : who}. It can be wrong, so check important answers.`}>
          {(control) => (
            <TextArea
              {...control}
              value={draft}
              onChange={(event) => {
                setDraft(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={chat.answering || draft.trim() === ''}>
            Send
          </Button>
          {chat.answering ? (
            <Button onClick={chat.stop}>Stop answer</Button>
          ) : (
            <Button onClick={chat.clear} disabled={chat.turns.length === 0}>
              New chat
            </Button>
          )}
        </div>
      </form>
    </div>
  );
}
