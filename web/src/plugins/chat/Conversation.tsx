import { useQuery, useQueryClient } from '@tanstack/react-query';
import {
  Fragment,
  Suspense,
  lazy,
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type FormEvent,
  type KeyboardEvent,
} from 'react';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { formatDateTime } from '../../ui/formatDate';
import { EmptyState, ErrorState, LoadingState } from '../../ui/states';
import { controlShape } from '../../ui/Field';
import {
  attachmentTypes,
  chatTeachingQuery,
  conversationQuery,
  conversationsQuery,
  uploadAttachment,
  type ChatAttachment,
  type ChatCompaction,
  type ChatModel,
  type ChatTeachingMode,
} from './api';
import { answeredBy, modelLabel, modelName } from './modelName';
import { answered, useChat, type Turn } from './useChat';
import { turnOf, useSavedChat } from './useSavedChat';

const Answer = lazy(() => import('./Answer').then(({ Answer }) => ({ default: Answer })));

const statusText: Record<Exclude<Turn['status'], 'complete' | 'failed'>, string> = {
  streaming: 'Writing the answer',
  cut_short: 'The answer reached the length limit and was cut short.',
  stopped: 'You stopped this answer.',
};

const starters = ['Explain gradient descent in simple words', 'What is overfitting and how do I spot it?'];

const strictnessText = {
  relaxed: 'relaxed',
  standard: 'standard',
  strict: 'strict',
} as const;

function TeachingChip({ mode }: { mode: ChatTeachingMode }) {
  if (mode.mode === 'direct') {
    return <Pill tone="info">Direct answers</Pill>;
  }
  const level = mode.strictness === null ? 'standard' : strictnessText[mode.strictness];
  return <Pill tone="info">{`Tutor mode, ${level}: hints before answers`}</Pill>;
}

function TurnView({ turn }: { turn: Turn }) {
  return (
    <li className="flex flex-col gap-2 border-b border-line px-4 py-3 last:border-b-0">
      <div
        data-speaker="you"
        className="flex max-w-[85%] flex-col gap-1 self-end rounded-box bg-side px-3 py-2 text-right"
      >
        <p className="text-xs font-semibold text-muted">You</p>
        <p className="text-sm whitespace-pre-wrap text-ink">{turn.question}</p>
        {turn.attachments.length === 0 ? null : (
          <p className="text-xs text-muted">
            Attached: {turn.attachments.map((attachment) => attachment.name).join(', ')}
          </p>
        )}
      </div>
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

function summarizedAfter(turns: readonly Turn[], covered: number) {
  let count = 0;
  return turns.findIndex((turn) => {
    count += answered(turn) ? 1 : 0;
    return count === covered;
  });
}

function SummaryMarker({ compaction }: { compaction: ChatCompaction }) {
  const questions = compaction.turns === 1 ? 'question' : `${String(compaction.turns)} questions`;
  return (
    <li data-marker="summary" className="border-b border-line px-4 py-1.5 text-xs text-muted">
      <details>
        <summary className="cursor-pointer">
          {`Earlier messages summarized. The model now reads a summary of the first ${questions}, which stay here in full.`}
        </summary>
        <p className="mt-1.5 whitespace-pre-wrap text-text">{compaction.summary}</p>
      </details>
    </li>
  );
}

interface EarlierChatsProps {
  open: string | undefined;
  disabled: boolean;
  onOpen: (id: string) => void;
}

function EarlierChats({ open, disabled, onOpen }: EarlierChatsProps) {
  const list = useQuery(conversationsQuery);
  return (
    <Panel title="Earlier chats" flush>
      {list.isPending ? (
        <div className="px-3">
          <LoadingState label="Loading your earlier chats" />
        </div>
      ) : list.isError ? (
        <div className="p-3">
          <ErrorState
            title="Your earlier chats could not be loaded"
            detail="Your current chat still works. Try again in a moment."
            onRetry={() => {
              void list.refetch();
            }}
          />
        </div>
      ) : list.data.length === 0 ? (
        <p className="p-4 text-sm text-muted">Your chats are kept here, so you can come back to them.</p>
      ) : (
        <ul aria-label="Earlier chats" className="max-h-96 overflow-y-auto">
          {list.data.map((conversation) => (
            <li key={conversation.id} className="border-b border-line last:border-b-0">
              <button
                type="button"
                disabled={disabled}
                aria-current={conversation.id === open ? 'true' : undefined}
                onClick={() => {
                  onOpen(conversation.id);
                }}
                className="flex w-full flex-col gap-0.5 px-3.5 py-2 text-left hover:bg-hover disabled:opacity-60 aria-[current=true]:bg-side"
              >
                <span className="text-sm font-medium text-ink">{conversation.title}</span>
                <span className="text-xs text-muted">
                  {formatDateTime(conversation.updated_at)} · {conversation.turns}{' '}
                  {conversation.turns === 1 ? 'question' : 'questions'}
                </span>
              </button>
            </li>
          ))}
        </ul>
      )}
    </Panel>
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
  const saved = useSavedChat(chat.turns, model);
  const client = useQueryClient();
  const teaching = useQuery(chatTeachingQuery);
  const [opening, setOpening] = useState<string>();
  const only = models.length === 1 ? models[0] : undefined;
  const reads = models.find((entry) => entry.id === model)?.vision ?? false;
  const withImages = [...attached, ...chat.turns.flatMap((turn) => turn.attachments)].some(
    (attachment) => attachment.images > 0,
  );

  const scroller = useRef<HTMLDivElement>(null);
  const pinned = useRef(true);
  const lastAnswer = chat.turns.at(-1)?.answer;
  const marker = chat.compaction === undefined ? -1 : summarizedAfter(chat.turns, chat.compaction.turns);
  useEffect(() => {
    const box = scroller.current;
    if (box !== null && pinned.current) {
      box.scrollTop = box.scrollHeight;
    }
  }, [chat.turns.length, lastAnswer]);

  function submit() {
    const question = draft.trim();
    if (question === '' || chat.answering || uploading) {
      return;
    }
    pinned.current = true;
    chat.ask(question, attached, saved.id);
    setDraft('');
    setAttached([]);
  }

  function send(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    submit();
  }

  function onKey(event: KeyboardEvent<HTMLTextAreaElement>) {
    if (event.key === 'Enter' && !event.shiftKey && !event.nativeEvent.isComposing) {
      event.preventDefault();
      submit();
    }
  }
  async function open(id: string) {
    setOpening(undefined);
    try {
      const conversation = await client.query(conversationQuery(id));
      const turns = conversation.turns.map(turnOf);
      saved.reset({ id, length: turns.length });
      chat.load(turns, conversation.compaction);
      setAttached([]);
      if (models.some((entry) => entry.id === conversation.model)) {
        onModel(conversation.model);
      }
    } catch (error) {
      setOpening(error instanceof Error ? error.message : 'This chat could not be opened.');
    }
  }

  function startOver() {
    saved.reset();
    chat.clear();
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
    <div className="grid h-[calc(100dvh-12rem)] min-h-[32rem] grid-rows-[auto_minmax(0,1fr)] gap-4 lg:grid-cols-[16rem_minmax(0,1fr)] lg:grid-rows-1">
      <div className="min-h-0 overflow-y-auto max-lg:max-h-40">
        <EarlierChats
          open={saved.id}
          disabled={chat.answering}
          onOpen={(id) => {
            void open(id);
          }}
        />
      </div>
      <section
        className="flex min-h-0 min-w-0 flex-col rounded-box border border-line bg-bg shadow-card"
      >
        <header className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-3.5 py-2">
          <h2 className="text-base font-semibold text-ink">Conversation</h2>
          {teaching.data === undefined ? null : <TeachingChip mode={teaching.data} />}
        </header>
        <div
          ref={scroller}
          onScroll={(event) => {
            const box = event.currentTarget;
            pinned.current = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
          }}
          className="min-h-0 flex-1 overflow-y-auto"
        >
          {opening === undefined ? null : (
            <p role="alert" className="px-4 pt-3 text-sm font-medium text-err">
              {opening}
            </p>
          )}
          {chat.turns.length === 0 ? (
            <div className="p-4">
              <EmptyState
                title="Start a conversation"
                detail="Type a question below and press Enter, or pick one of these to ask it now. The model sees the whole conversation."
                action={starters.map((starter) => (
                  <Button
                    key={starter}
                    onClick={() => {
                      pinned.current = true;
                      chat.ask(starter);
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
                <Fragment key={index}>
                  <TurnView turn={turn} />
                  {index === marker && chat.compaction !== undefined ? (
                    <SummaryMarker compaction={chat.compaction} />
                  ) : null}
                </Fragment>
              ))}
            </ol>
          )}
          {saved.failure === undefined ? null : (
            <p role="alert" className="px-4 pb-3 text-sm text-warn">
              {saved.failure} This chat is still here until you leave the page.
            </p>
          )}
        </div>
        <form aria-label="Send a message" onSubmit={send} className="sticky bottom-0 flex flex-col gap-2 border-t border-line bg-bg p-3">
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
            {only === undefined ? (
              <label className="flex items-center gap-2 text-text">
                Choose a model
                <select
                  value={model}
                  onChange={(event) => {
                    onModel(event.target.value);
                  }}
                  className={`max-w-56 ${controlShape}`}
                >
                  {models.map((entry) => (
                    <option key={entry.id} value={entry.id}>
                      {modelLabel(entry)}
                    </option>
                  ))}
                </select>
              </label>
            ) : (
              <p className="text-text">
                Model: <span className="font-semibold text-ink">{modelLabel(only)}</span>
              </p>
            )}
            <label className="cursor-pointer text-text underline">
              Attach files
              <input
                type="file"
                multiple
                accept={attachmentTypes}
                disabled={uploading || chat.answering}
                title="PDF, Word, images, Excel, CSV, PowerPoint; up to 20 MB each"
                onChange={(event) => {
                  void attach(event);
                }}
                className="sr-only"
              />
            </label>
            {uploading ? <span className="text-xs text-muted">Reading the file</span> : null}
          </div>
          {uploadFailure === undefined ? null : (
            <p role="alert" className="text-sm font-medium text-err">
              {uploadFailure}
            </p>
          )}
          {attached.length === 0 ? null : (
            <ul aria-label="Attached files" className="flex flex-wrap gap-2">
              {attached.map((attachment) => (
                <li
                  key={attachment.id}
                  className="flex items-center gap-2 rounded-box border border-line px-2 py-1 text-xs text-ink"
                >
                  <span>{attachment.name}</span>
                  {attachment.notes.length === 0 ? null : (
                    <span className="text-muted">{attachment.notes.join(' ')}</span>
                  )}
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
              This model cannot read images, so only the text of your files is sent. Choose a model that reads images to
              send pictures, scans and slides.
            </p>
          ) : null}
          <div className="flex items-end gap-2">
            <label className="sr-only" htmlFor="chat-message">
              Message
            </label>
            <textarea
              id="chat-message"
              rows={2}
              value={draft}
              placeholder={`Message ${answeredBy(model, student)}. Enter sends, Shift+Enter adds a line.`}
              onChange={(event) => {
                setDraft(event.target.value);
              }}
              onKeyDown={onKey}
              className="max-h-40 min-h-10 flex-1 resize-y rounded-box border border-line-strong bg-bg px-2.5 py-2 text-sm text-text"
            />
            <Button type="submit" variant="primary" disabled={chat.answering || uploading || draft.trim() === ''}>
              Send
            </Button>
            {chat.answering ? (
              <Button onClick={chat.stop}>Stop answer</Button>
            ) : (
              <Button onClick={startOver} disabled={chat.turns.length === 0 && attached.length === 0}>
                New chat
              </Button>
            )}
          </div>
          <p className="text-xs text-muted">
            {`Answers come from ${answeredBy(model, student)}. It can be wrong, so check important answers.`}
            {chat.turns.length === 0 || only !== undefined
              ? null
              : ' Switching keeps this conversation; the next answer comes from the model you choose.'}
          </p>
        </form>
      </section>
    </div>
  );
}
