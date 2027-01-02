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
import { StudioApiError } from '../../api/client';
import { PageBar, PageSide } from '../../shell/PageBar';
import { useShellStore } from '../../shell/shellStore';
import { Button, Spinner } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Icon } from '../../ui/Icon';
import { formatDateTime } from '../../ui/formatDate';
import { LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import {
  attachmentTypes,
  chatTeachingQuery,
  conversationQuery,
  conversationsQuery,
  forgetConversation,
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

const starters = [
  'Explain gradient descent in simple words',
  'What is overfitting and how do I spot it?',
  'Quiz me on precision and recall',
];

const strictnessText = {
  relaxed: 'relaxed',
  standard: 'standard',
  strict: 'strict',
} as const;

function teachingText(mode: ChatTeachingMode) {
  return mode.mode === 'direct'
    ? { short: 'Direct answers', long: 'The model answers directly.' }
    : {
        short: 'Hints first',
        long: `Tutor mode, ${mode.strictness === null ? 'standard' : strictnessText[mode.strictness]}: hints before answers`,
      };
}

function CopyAnswer({ text }: { text: string }) {
  const show = useToasts((state) => state.show);
  return (
    <button
      type="button"
      aria-label="Copy the answer"
      title="Copy the answer"
      onClick={() => {
        navigator.clipboard.writeText(text).then(
          () => {
            show('Copied the answer.', 'ok');
          },
          () => {
            show('Copying did not work. Select the answer and copy it by hand.', 'err');
          },
        );
      }}
      className="-ml-2 flex size-9 items-center justify-center self-start rounded-pill text-muted hover:bg-side hover:text-ink"
    >
      <Icon name="copy" size={16} />
    </button>
  );
}

interface TurnViewProps {
  turn: Turn;
  named: boolean;
  onAgain: (() => void) | undefined;
}

function TurnView({ turn, named, onAgain }: TurnViewProps) {
  return (
    <li className="flex flex-col gap-4 pb-10 motion-safe:animate-fade-in">
      <div data-speaker="you" className="flex max-w-[80%] min-w-0 flex-col gap-1.5 self-end rounded-[22px] bg-side px-5 py-3">
        <p className="sr-only">You</p>
        <p className="text-base break-words whitespace-pre-wrap text-ink">{turn.question}</p>
        {turn.attachments.length === 0 ? null : (
          <p className="text-sm text-muted">
            Attached: {turn.attachments.map((attachment) => attachment.name).join(', ')}
          </p>
        )}
      </div>
      <p className={named ? 'text-sm font-medium text-ink' : 'sr-only'}>{modelName(turn.model)}</p>
      {turn.answer === '' ? null : (
        <Suspense fallback={<p className="text-base whitespace-pre-wrap text-text">{turn.answer}</p>}>
          <Answer text={turn.answer} complete={turn.status !== 'streaming'} />
        </Suspense>
      )}
      {turn.status === 'failed' ? (
        <p role="alert" className="rounded-box bg-err-bg px-4 py-3 text-sm text-err">
          {turn.failure}
        </p>
      ) : null}
      {turn.status === 'streaming' ? (
        <p className="flex items-center gap-2.5 text-sm text-muted">
          <span aria-hidden="true" className="size-2.5 rounded-pill bg-brand motion-safe:animate-pulse" />
          {statusText.streaming}
        </p>
      ) : null}
      {turn.status === 'cut_short' || turn.status === 'stopped' ? (
        <p className="text-sm text-muted">{statusText[turn.status]}</p>
      ) : null}
      {turn.status === 'streaming' ? null : (
        <div className="flex items-center gap-2 empty:hidden">
          {turn.answer === '' ? null : <CopyAnswer text={turn.answer} />}
          {onAgain === undefined || (turn.status !== 'failed' && turn.status !== 'stopped') ? null : (
            <Button size="sm" onClick={onAgain}>
              Ask again
            </Button>
          )}
        </div>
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
    <li data-marker="summary" className="mb-10 rounded-box bg-side px-5 py-3 text-sm text-muted">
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
  if (list.isPending) {
    return (
      <div className="pl-10">
        <LoadingState label="Loading your earlier chats" />
      </div>
    );
  }
  if (list.isError) {
    return (
      <div role="alert" className="flex flex-col items-start gap-2 py-2 pl-10 text-sm text-muted">
        Your earlier chats could not be loaded
        <Button
          size="sm"
          onClick={() => {
            void list.refetch();
          }}
        >
          Try again
        </Button>
      </div>
    );
  }
  if (list.data.length === 0) {
    return <p className="py-2 pr-2 pl-10 text-sm text-muted">Your chats are kept here.</p>;
  }
  return (
    <ul aria-label="Earlier chats" className="my-1 flex max-h-[45vh] flex-col overflow-y-auto">
      {list.data.map((conversation) => (
        <li key={conversation.id}>
          <button
            type="button"
            disabled={disabled}
            aria-current={conversation.id === open ? 'true' : undefined}
            title={conversation.title}
            onClick={() => {
              onOpen(conversation.id);
            }}
            className="block h-9 w-full truncate rounded-box pr-3 pl-10 text-left text-sm text-muted hover:text-ink disabled:opacity-60 aria-[current=true]:font-medium aria-[current=true]:text-ink"
          >
            {conversation.title}
            <span className="sr-only">
              {`${formatDateTime(conversation.updated_at)} · ${String(conversation.turns)} ${conversation.turns === 1 ? 'question' : 'questions'}`}
            </span>
          </button>
        </li>
      ))}
    </ul>
  );
}

interface ConversationProps {
  models: readonly ChatModel[];
  model: string;
  onModel: (model: string) => void;
  student: boolean;
  intro: string;
}

export function Conversation({ models, model, onModel, student, intro }: ConversationProps) {
  const [draft, setDraft] = useState('');
  const [attached, setAttached] = useState<readonly ChatAttachment[]>([]);
  const [uploading, setUploading] = useState(false);
  const [uploadFailure, setUploadFailure] = useState<string>();
  const chat = useChat(model);
  const saved = useSavedChat(chat.turns, model);
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const teaching = useQuery(chatTeachingQuery);
  const collapsed = useShellStore((state) => state.navCollapsed);
  const expandNav = useShellStore((state) => state.toggleNavCollapsed);
  const openNav = useShellStore((state) => state.toggleNav);
  const closeNav = useShellStore((state) => state.closeNav);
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
      saved.reset({ id, turns });
      chat.load(turns, conversation.compaction);
      setAttached([]);
      if (models.some((entry) => entry.id === conversation.model)) {
        onModel(conversation.model);
      }
    } catch (error) {
      setOpening(error instanceof Error ? error.message : 'This chat could not be opened.');
    }
  }

  function showEarlier() {
    if (window.matchMedia('(min-width: 768px)').matches) {
      expandNav();
    } else {
      openNav();
    }
  }

  function remove(id: string) {
    forgetConversation(id).then(
      () => {
        startOver();
        client.removeQueries({ queryKey: conversationQuery(id).queryKey });
        show('Deleted the chat.', 'ok');
        return client.invalidateQueries({ queryKey: conversationsQuery.queryKey, exact: true });
      },
      (error: unknown) => {
        show(error instanceof StudioApiError ? error.message : 'The chat could not be deleted. Try again.', 'err');
      },
    );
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

  const empty = chat.turns.length === 0;
  const lesson = teaching.data === undefined ? null : teachingText(teaching.data);

  return (
    <>
      <PageBar>
        <span className="truncate text-sm font-medium text-ink">AI chat</span>
        <span className="flex items-center gap-1">
          <button
            type="button"
            aria-label="Show earlier chats"
            title="Show earlier chats"
            onClick={showEarlier}
            className={`flex size-10 items-center justify-center rounded-pill text-ink hover:bg-side ${collapsed ? '' : 'md:hidden'}`}
          >
            <Icon name="history" />
          </button>
          {saved.id === undefined || chat.answering ? null : (
            <ConfirmButton
              variant="ghost"
              title="Delete this chat?"
              detail="Its questions and answers are removed for good."
              confirm="Delete"
              danger
              aria-label="Delete this chat"
              onConfirm={() => {
                remove(saved.id ?? '');
              }}
            >
              Delete
            </ConfirmButton>
          )}
          <button
            type="button"
            onClick={startOver}
            disabled={chat.answering || (empty && attached.length === 0)}
            className="flex h-10 items-center gap-2 rounded-pill px-3.5 text-sm font-medium text-ink hover:bg-side disabled:text-muted disabled:hover:bg-transparent"
          >
            <Icon name="compose" />
            <span className="sr-only whitespace-nowrap sm:not-sr-only">New chat</span>
          </button>
        </span>
      </PageBar>
      <PageSide>
        <EarlierChats
          open={saved.id}
          disabled={chat.answering}
          onOpen={(id) => {
            closeNav();
            void open(id);
          }}
        />
      </PageSide>
      <div
        data-fill=""
        ref={scroller}
        onScroll={(event) => {
          const box = event.currentTarget;
          pinned.current = box.scrollHeight - box.scrollTop - box.clientHeight < 40;
        }}
        className="min-h-0 flex-1 overflow-y-auto"
      >
        <div className={`mx-auto flex min-h-full w-full max-w-3xl flex-col px-4 sm:px-6 ${empty ? 'justify-center pb-[12vh]' : 'pt-6'}`}>
          {opening === undefined ? null : (
            <p role="alert" className="mb-4 rounded-box bg-err-bg px-4 py-3 text-sm text-err">
              {opening}
            </p>
          )}
          {empty ? (
            <div className="mb-8 flex flex-col gap-2 text-center motion-safe:animate-fade-in">
              <h2 className="text-2xl font-medium tracking-[-0.035em] text-ink">What do you want to understand?</h2>
              <p className="text-md text-muted">{intro}</p>
            </div>
          ) : (
            <ol aria-label="Conversation" aria-live="polite" className="flex flex-1 flex-col">
              {chat.turns.map((turn, index) => (
                <Fragment key={index}>
                  <TurnView
                    turn={turn}
                    named={only === undefined}
                    onAgain={
                      index === chat.turns.length - 1
                        ? () => {
                            pinned.current = true;
                            chat.askAgain(saved.id);
                          }
                        : undefined
                    }
                  />
                  {index === marker && chat.compaction !== undefined ? (
                    <SummaryMarker compaction={chat.compaction} />
                  ) : null}
                </Fragment>
              ))}
            </ol>
          )}
          {saved.failure === undefined ? null : (
            <p role="alert" className="mb-4 rounded-box bg-warn-bg px-4 py-3 text-sm text-warn">
              {saved.failure} This chat is still here until you leave the page.
            </p>
          )}
          <form
            aria-label="Send a message"
            onSubmit={send}
            className={`sticky bottom-0 flex flex-col gap-3 ${empty ? '' : 'bg-bg pb-4'}`}
          >
            {uploadFailure === undefined ? null : (
              <p role="alert" className="px-2 text-sm text-err">
                {uploadFailure}
              </p>
            )}
            {withImages && !reads ? (
              <p role="status" className="px-2 text-sm text-warn">
                This model cannot read images, so only the text of your files is sent. Choose a model that reads images to
                send pictures, scans and slides.
              </p>
            ) : null}
            <div className="flex flex-col gap-1 rounded-[28px] bg-bg p-2.5 shadow-cell focus-within:shadow-cell-active motion-safe:transition-shadow">
              {attached.length === 0 ? null : (
                <ul aria-label="Attached files" className="flex flex-wrap gap-2 px-1.5 pt-1.5">
                  {attached.map((attachment) => (
                    <li key={attachment.id} className="flex items-center gap-2 rounded-box bg-side py-1.5 pr-1.5 pl-3 text-sm text-ink">
                      <Icon name="file" size={16} />
                      <span>{attachment.name}</span>
                      {attachment.notes.length === 0 ? null : <span className="text-muted">{attachment.notes.join(' ')}</span>}
                      <button
                        type="button"
                        aria-label={`Remove ${attachment.name}`}
                        onClick={() => {
                          setAttached((current) => current.filter((entry) => entry.id !== attachment.id));
                        }}
                        className="flex size-7 items-center justify-center rounded-pill text-muted hover:bg-line hover:text-ink"
                      >
                        <Icon name="close" size={12} />
                      </button>
                    </li>
                  ))}
                </ul>
              )}
              <label className="sr-only" htmlFor="chat-message">
                Message
              </label>
              <textarea
                id="chat-message"
                rows={1}
                value={draft}
                placeholder={`Message ${answeredBy(model, student)}`}
                onChange={(event) => {
                  setDraft(event.target.value);
                }}
                onKeyDown={onKey}
                className="field-sizing-content max-h-52 min-h-12 w-full resize-none border-0 bg-transparent px-3.5 py-2.5 text-md text-ink focus-visible:shadow-none"
              />
              <div className="flex items-center gap-1.5">
                <label
                  title="Attach files: PDF, Word, images, Excel, CSV, PowerPoint, up to 20 MB each"
                  className="flex size-10 shrink-0 cursor-pointer items-center justify-center rounded-pill text-ink hover:bg-side has-focus-visible:outline-2 has-focus-visible:outline-action"
                >
                  <span className="sr-only">Attach files</span>
                  {uploading ? <Spinner className="size-4" /> : <Icon name="attach" />}
                  <input
                    type="file"
                    multiple
                    accept={attachmentTypes}
                    disabled={uploading || chat.answering}
                    onChange={(event) => {
                      void attach(event);
                    }}
                    className="sr-only"
                  />
                </label>
                {lesson === null ? null : (
                  <span title={lesson.long} className="truncate px-2 text-sm text-muted">
                    <span className="sr-only">{lesson.long}</span>
                    <span aria-hidden="true">{lesson.short}</span>
                  </span>
                )}
                <span className="ml-auto flex min-w-0 items-center gap-2">
                  {only === undefined ? (
                    <span className="relative min-w-0">
                      <select
                        aria-label="Choose a model"
                        value={model}
                        onChange={(event) => {
                          onModel(event.target.value);
                        }}
                        className="h-10 w-full max-w-60 cursor-pointer appearance-none truncate rounded-pill border-0 bg-transparent pr-8 pl-3.5 text-sm text-ink hover:bg-side"
                      >
                        {models.map((entry) => (
                          <option key={entry.id} value={entry.id}>
                            {modelLabel(entry)}
                          </option>
                        ))}
                      </select>
                      <span className="pointer-events-none absolute inset-y-0 right-3 flex items-center text-muted">
                        <Icon name="down" size={12} />
                      </span>
                    </span>
                  ) : (
                    <span className="truncate px-2 text-sm text-muted">{modelLabel(only)}</span>
                  )}
                  {chat.answering ? (
                    <button
                      type="button"
                      aria-label="Stop answer"
                      title="Stop answer"
                      onClick={chat.stop}
                      className="flex size-10 shrink-0 items-center justify-center rounded-pill bg-ink text-bg hover:bg-action"
                    >
                      <span aria-hidden="true" className="size-3 rounded-[3px] bg-current" />
                    </button>
                  ) : (
                    <button
                      type="submit"
                      aria-label="Send"
                      title="Send (Enter). Shift + Enter adds a line."
                      disabled={uploading || draft.trim() === ''}
                      className="flex size-10 shrink-0 items-center justify-center rounded-pill bg-button text-bg hover:bg-action disabled:bg-hover disabled:text-muted"
                    >
                      <Icon name="up" />
                    </button>
                  )}
                </span>
              </div>
            </div>
            <p className="px-4 text-center text-xs text-muted">
              {`Answers come from ${answeredBy(model, student)}. It can be wrong, so check important answers.`}
              {empty || only !== undefined
                ? null
                : ' Switching keeps this conversation; the next answer comes from the model you choose.'}
            </p>
          </form>
          {empty ? (
            <ul aria-label="Questions to start with" className="mt-6 flex flex-wrap justify-center gap-2">
              {starters.map((starter) => (
                <li key={starter}>
                  <button
                    type="button"
                    onClick={() => {
                      pinned.current = true;
                      chat.ask(starter);
                    }}
                    className="min-h-10 rounded-pill bg-side px-4 py-2 text-sm text-text hover:bg-hover hover:text-ink"
                  >
                    {starter}
                  </button>
                </li>
              ))}
            </ul>
          ) : null}
        </div>
      </div>
    </>
  );
}
