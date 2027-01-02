import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { useWorkspace } from "../../shell/workspace";
import { Button, ButtonLink } from "../../ui/Button";
import { PageHead } from "../../ui/PageHead";
import { EmptyState } from "../../ui/states";
import { formatDateTime } from "../../ui/formatDate";
import {
  type InboxMessage,
  type NotificationInbox,
  inboxQuery,
  markRead,
} from "./api";
import { placeOf } from "./topics";

function Message({ message }: { message: InboxMessage }) {
  const client = useQueryClient();
  const read = useMutation({
    mutationFn: () => markRead(message.id),
    onSuccess: () =>
      client.invalidateQueries({ queryKey: inboxQuery.queryKey }),
  });
  const { paths } = useWorkspace();
  const place = placeOf(message.topic);
  const unread = message.read_at === null;
  return (
    <li className="grid grid-cols-[0.5rem_minmax(0,1fr)] items-start gap-x-4 gap-y-3 px-5 py-5 sm:grid-cols-[0.5rem_minmax(0,1fr)_auto] sm:px-6">
      <span aria-hidden="true" className={`mt-2 size-2 rounded-pill ${unread ? "bg-brand" : "bg-line-strong"}`} />
      <div className="flex min-w-0 flex-col gap-1">
        <div className="flex flex-wrap items-baseline gap-x-3">
          <strong className={`text-base text-ink ${unread ? "font-medium" : "font-normal"}`}>{message.subject}</strong>
          {unread ? <span className="sr-only">New</span> : null}
          <time dateTime={message.created_at} className="text-sm text-muted">
            {formatDateTime(message.created_at)}
          </time>
        </div>
        <p className="max-w-[68ch] whitespace-pre-line text-base text-muted">{message.body}</p>
      </div>
      <div className="flex flex-wrap gap-2 max-sm:col-start-2">
        {unread ? (
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              read.mutate();
            }}
            disabled={read.isPending}
          >
            Mark as read
          </Button>
        ) : null}
        {place === undefined || !paths.has(place.path) ? null : (
          <ButtonLink
            size="sm"
            to={place.path}
            onClick={() => {
              if (unread) {
                read.mutate();
              }
            }}
          >
            {place.label}
          </ButtonLink>
        )}
      </div>
    </li>
  );
}

function ReadAll({ messages }: { messages: readonly InboxMessage[] }) {
  const client = useQueryClient();
  const readAll = useMutation({
    mutationFn: async () => {
      for (const message of messages) {
        await markRead(message.id);
      }
    },
    onSettled: () => client.invalidateQueries({ queryKey: inboxQuery.queryKey }),
  });
  return (
    <div className="flex items-center gap-3">
      {readAll.isError ? <span role="alert" className="text-sm text-err">Some messages could not be marked. Try again.</span> : null}
      <Button size="sm" disabled={readAll.isPending} onClick={() => { readAll.mutate(); }}>
        Mark all as read
      </Button>
    </div>
  );
}

function Inbox({ inbox }: { inbox: NotificationInbox }) {
  const unread = inbox.messages.filter((message) => message.read_at === null);
  return (
    <>
      {inbox.email_ready ? null : (
        <p className="mb-3 text-sm text-muted">
          Email is not set up on this server, so your notifications are kept
          here instead.
        </p>
      )}
      {inbox.messages.length === 0 ? (
        <EmptyState
          title="No messages"
          detail="Decisions and notices that could not be emailed to you appear here."
        />
      ) : (
        <section className="flex flex-col gap-4">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 className="text-lg font-medium tracking-tight text-ink">
              {inbox.unread === 0 ? "All read" : `${String(inbox.unread)} unread`}
            </h2>
            {unread.length > 1 ? <ReadAll messages={unread} /> : null}
          </div>
          <ul aria-label="Messages" className="flex flex-col divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell">
            {inbox.messages.map((message) => (
              <Message key={message.id} message={message} />
            ))}
          </ul>
        </section>
      )}
    </>
  );
}

export default function MessagesPage() {
  const inbox = useQuery(inboxQuery);
  return (
    <>
      <PageHead
        title="My messages"
        subtitle="News about your labs, requests and grades."
      />
      <QueryStatus
        query={inbox}
        loading="Loading your messages"
        failure="Your messages could not be loaded"
      >
        {(loaded) => <Inbox inbox={loaded} />}
      </QueryStatus>
    </>
  );
}
