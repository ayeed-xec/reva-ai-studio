import { useQuery } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import { formatDateTime } from '../../ui/formatDate';

export const MESSAGES_EVERY_MS = 30_000;

export function MentorMessages({ lab }: { lab: string }) {
  const messages = useQuery({
    queryKey: ['planner', 'messages', lab],
    queryFn: async () =>
      (await answerOf(studioApi.GET('/api/planner/messages', { params: { query: { labId: lab } } }))).messages,
    refetchInterval: MESSAGES_EVERY_MS,
    retry: false,
  });
  const shown = messages.data ?? [];
  if (shown.length === 0) {
    return null;
  }
  return (
    <section aria-label="Messages from your mentor" className="rounded-box border border-info bg-info-bg px-3 py-2 text-sm">
      <h2 className="font-semibold text-info">Messages from your mentor</h2>
      <ul className="mt-1 grid gap-1">
        {shown.slice(0, 5).map((message) => (
          <li key={message.id}>
            <span className="text-muted">{formatDateTime(message.sentAt)}:</span> {message.body}
          </li>
        ))}
      </ul>
    </section>
  );
}
