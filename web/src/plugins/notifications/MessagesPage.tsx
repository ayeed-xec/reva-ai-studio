import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { PageHead } from "../../ui/PageHead";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { EmptyState } from "../../ui/states";
import { formatDateTime } from "../../ui/formatDate";
import {
  type InboxMessage,
  type NotificationInbox,
  inboxQuery,
  markRead,
} from "./api";

function Message({ message }: { message: InboxMessage }) {
  const client = useQueryClient();
  const read = useMutation({
    mutationFn: () => markRead(message.id),
    onSuccess: () =>
      client.invalidateQueries({ queryKey: inboxQuery.queryKey }),
  });
  return (
    <li className="flex flex-col gap-1 border-b border-line py-3 last:border-b-0">
      <div className="flex flex-wrap items-center gap-2">
        <strong className="text-sm text-ink">{message.subject}</strong>
        {message.read_at === null ? <Pill tone="info">New</Pill> : null}
        <span className="text-xs text-muted">
          {formatDateTime(message.created_at)}
        </span>
      </div>
      <p className="whitespace-pre-line text-sm text-text">{message.body}</p>
      {message.read_at === null ? (
        <div>
          <Button
            onClick={() => {
              read.mutate();
            }}
            disabled={read.isPending}
          >
            Mark as read
          </Button>
        </div>
      ) : null}
    </li>
  );
}

function Inbox({ inbox }: { inbox: NotificationInbox }) {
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
        <Panel title={`${String(inbox.unread)} unread`}>
          <ul aria-label="Messages">
            {inbox.messages.map((message) => (
              <Message key={message.id} message={message} />
            ))}
          </ul>
        </Panel>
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
        subtitle="Notices about your reservations, requests and grades that were not emailed to you."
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
