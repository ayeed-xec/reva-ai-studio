import { Suspense, lazy, useState, type ChangeEvent, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { attachmentTypes, uploadAttachment, type ChatAttachment, type ChatModel } from './api';
import { answeredBy, modelLabel, modelName } from './modelName';
import { useChat, type Turn } from './useChat';

const Answer = lazy(() => import('./Answer').then(({ Answer }) => ({ default: Answer })));

const statusText: Record<Exclude<Turn['status'], 'complete' | 'failed'>, string> = {
  streaming: 'Writing the answer',
  cut_short: 'The answer reached the length limit and was cut short.',
  stopped: 'You stopped this answer.',
};

const starters = ['Explain gradient descent in simple words', 'What is overfitting and how do I spot it?'];

function TurnView({ turn }: { turn: Turn }) {
  return (
    <li className="flex flex-col gap-2 border-b border-line px-4 py-3 last:border-b-0">
      <p className="text-xs font-semibold text-muted">You</p>
      <p className="text-sm whitespace-pre-wrap text-ink">{turn.question}</p>
      {turn.attachments.length === 0 ? null : (
        <p className="text-xs text-muted">Attached: {turn.attachments.map((attachment) => attachment.name).join(', ')}</p>
      )}
      <p className="text-xs font-semibold text-muted">{modelName(turn.model)}</p>
      {turn.answer === '' ? null : (
        <Suspense fallback={<p className="text-sm whitespace-pre-wrap text-text">{turn.answer}</p>}>
          <Answer text={turn.answer} complete={turn.status !== 'streaming'} />
        </Suspense>
      )}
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

interface ConversationProps {
  models: readonly ChatModel[];
  model: string;
  onModel: (model: string) => void;
  student: boolean;
}

export function Conversation({ models, model, onModel, student }: ConversationProps) {
  const [draft, setDraft] = useState('');
  const [attached, setAttached] = useState<readonly ChatAttachment[]>([]);
  const [uploading, setUploading] = useState(false);
  const [uploadFailure, setUploadFailure] = useState<string>();
  const chat = useChat(model);
  const only = models.length === 1 ? models[0] : undefined;
  const reads = models.find((entry) => entry.id === model)?.vision ?? false;
  const withImages = [...attached, ...chat.turns.flatMap((turn) => turn.attachments)].some((attachment) => attachment.images > 0);

  function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const question = draft.trim();
    if (question === '' || chat.answering || uploading) {
      return;
    }
    chat.ask(question, attached);
    setDraft('');
    setAttached([]);
  }

  async function attach(event: ChangeEvent<HTMLInputElement>) {
    const files = [...(event.target.files ?? [])];
    event.target.value = '';
    setUploadFailure(undefined);
    setUploading(true);
    try {
      for (const file of files) {
        const stored = await uploadAttachment(file);
        setAttached((current) => [...current, stored]);
      }
    } catch (error) {
      setUploadFailure(error instanceof Error ? error.message : 'The file could not be attached.');
    } finally {
      setUploading(false);
    }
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
              <TurnView key={index} turn={turn} />
            ))}
          </ol>
        )}
      </Panel>
      <form aria-label="Send a message" onSubmit={send} className="flex flex-col gap-3">
        {only === undefined ? (
          <Field
            label="Choose a model"
            {...(chat.turns.length === 0
              ? {}
              : { hint: 'Switching keeps this conversation; the next answer comes from the model you choose.' })}
          >
            {(control) => (
              <Select
                {...control}
                value={model}
                options={models.map((entry) => ({ value: entry.id, label: modelLabel(entry) }))}
                onChange={(event) => {
                  onModel(event.target.value);
                }}
              />
            )}
          </Field>
        ) : (
          <p className="text-sm text-text">
            Model: <span className="font-semibold text-ink">{modelLabel(only)}</span>
          </p>
        )}
        <Field label="Message" hint={`Answers come from ${answeredBy(model, student)}. It can be wrong, so check important answers.`}>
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
        <div className="flex flex-col gap-2">
          <label className="flex flex-col gap-1 text-sm font-medium text-ink">
            Attach files (PDF, images, Excel, CSV, PowerPoint; up to 20 MB each)
            <input
              type="file"
              multiple
              accept={attachmentTypes}
              disabled={uploading || chat.answering}
              onChange={(event) => {
                void attach(event);
              }}
              className="text-sm text-text file:mr-3 file:rounded-box file:border file:border-line file:bg-side file:px-3 file:py-1 file:text-sm file:text-ink"
            />
          </label>
          {uploading ? <p className="text-xs text-muted">Reading the file</p> : null}
          {uploadFailure === undefined ? null : (
            <p role="alert" className="text-sm font-medium text-err">
              {uploadFailure}
            </p>
          )}
          {attached.length === 0 ? null : (
            <ul aria-label="Attached files" className="flex flex-wrap gap-2">
              {attached.map((attachment) => (
                <li key={attachment.id} className="flex items-center gap-2 rounded-box border border-line px-2 py-1 text-xs text-ink">
                  <span>{attachment.name}</span>
                  {attachment.notes.length === 0 ? null : <span className="text-muted">{attachment.notes.join(' ')}</span>}
                  <Button
                    onClick={() => {
                      setAttached((current) => current.filter((entry) => entry.id !== attachment.id));
                    }}
                    aria-label={`Remove ${attachment.name}`}
                  >
                    Remove
                  </Button>
                </li>
              ))}
            </ul>
          )}
          {withImages && !reads ? (
            <p role="status" className="text-sm text-warn">
              This model cannot read images, so only the text of your files is sent. Choose a model that reads images to send pictures, scans and slides.
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={chat.answering || uploading || draft.trim() === ''}>
            Send
          </Button>
          {chat.answering ? (
            <Button onClick={chat.stop}>Stop answer</Button>
          ) : (
            <Button
              onClick={() => {
                chat.clear();
                setAttached([]);
              }}
              disabled={chat.turns.length === 0 && attached.length === 0}
            >
              New chat
            </Button>
          )}
        </div>
      </form>
    </div>
  );
}
