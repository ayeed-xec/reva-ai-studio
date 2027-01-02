import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Segmented } from '../../ui/Segmented';
import { EmptyState } from '../../ui/states';
import { topicName } from './topics';
import { deliveriesQuery, preferencesQuery, type DeliveryState, type NotificationDelivery } from './api';
import { formatDateTime } from '../../ui/formatDate';

const states: Record<DeliveryState, { label: string; tone: PillTone }> = {
  queued: { label: 'Queued', tone: 'info' },
  retrying: { label: 'Retrying', tone: 'warn' },
  delivered: { label: 'Delivered', tone: 'ok' },
  failed: { label: 'Failed', tone: 'err' },
};

const channelNotSetUp: Record<NotificationDelivery['channel'], string> = {
  email: 'Email is not set up.',
  teams: 'This Teams channel is not set up.',
  muted: 'This person had turned notifications off.',
};

function reason(delivery: NotificationDelivery, error: string) {
  const plain = error.startsWith('no delivery route is configured') ? channelNotSetUp[delivery.channel] : error;
  const kept = delivery.state === 'failed' && (delivery.subject !== null || delivery.address === null);
  return kept ? `${plain} The person can read it under My messages.` : plain;
}

function detail(delivery: NotificationDelivery) {
  if (delivery.last_error !== null) {
    return reason(delivery, delivery.last_error);
  }
  if (delivery.state === 'queued' && new Date(delivery.deliver_after).getTime() > Date.now()) {
    return `Held for quiet hours until ${formatDateTime(delivery.deliver_after)}`;
  }
  return delivery.subject ?? '—';
}

function destination(delivery: NotificationDelivery) {
  if (delivery.address === null) {
    return 'No address on record';
  }
  return delivery.channel === 'teams' ? `Teams: ${delivery.address}` : delivery.address;
}

type Filter = 'all' | 'failed' | 'waiting' | 'delivered';

const SHOWN = 25;

const filterOf: Record<DeliveryState, Filter> = {
  queued: 'waiting',
  retrying: 'waiting',
  delivered: 'delivered',
  failed: 'failed',
};

const filterNames: readonly { value: Filter; label: string }[] = [
  { value: 'all', label: 'All' },
  { value: 'failed', label: 'Failed' },
  { value: 'waiting', label: 'Waiting' },
  { value: 'delivered', label: 'Delivered' },
];

function matches(delivery: NotificationDelivery, words: string) {
  const text = [topicName(delivery.topic), delivery.topic, delivery.recipient_name, delivery.address ?? '', delivery.subject ?? ''];
  return text.join(' ').toLowerCase().includes(words.trim().toLowerCase());
}

const filterEmpty: Record<Filter, string> = {
  all: 'No notifications.',
  failed: 'No failed notifications.',
  waiting: 'No notifications are waiting.',
  delivered: 'No delivered notifications.',
};

function attemptsText(attempts: number) {
  return attempts === 1 ? '1 attempt' : `${String(attempts)} attempts`;
}

function Log({ list }: { list: readonly NotificationDelivery[] }) {
  const [filter, setFilter] = useState<Filter>('all');
  const [words, setWords] = useState('');
  const [shown, setShown] = useState(SHOWN);
  const named = list.filter((delivery) => matches(delivery, words));
  const inFilter = (value: Filter) =>
    value === 'all' ? named : named.filter((delivery) => filterOf[delivery.state] === value);
  const found = inFilter(filter);
  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="-mx-1 max-w-full overflow-x-auto px-1">
          <div className="w-max">
            <Segmented
              label="State"
              options={filterNames.map(({ value, label }) => ({
                value,
                label: `${label} ${String(inFilter(value).length)}`,
              }))}
              value={filter}
              onChange={(value) => {
                setFilter(value);
                setShown(SHOWN);
              }}
            />
          </div>
        </div>
        <div className="w-full sm:w-72">
          <TextInput
            type="search"
            aria-label="Find a person or a message"
            placeholder="Find a person or a message"
            value={words}
            onChange={(event) => {
              setWords(event.target.value);
              setShown(SHOWN);
            }}
          />
        </div>
      </div>
      {found.length === 0 ? (
        <p role="status" className="py-6 text-base text-muted">
          {words.trim() === '' ? filterEmpty[filter] : 'Nothing matches what you typed.'}
        </p>
      ) : (
        <ul aria-label="Sent notifications" className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell">
          {found.slice(0, shown).map((delivery) => (
            <li
              key={delivery.id}
              className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-6 gap-y-3 px-6 py-4 text-sm hover:bg-side lg:grid-cols-[minmax(0,1fr)_14rem_6rem_9.5rem] lg:items-center"
            >
              <div className="flex min-w-0 flex-col gap-0.5">
                <p className="flex flex-wrap items-baseline gap-x-2">
                  <span className="font-medium text-ink">{topicName(delivery.topic)}</span>
                  <span className="font-mono text-xs text-muted">{delivery.topic}</span>
                </p>
                <p className="max-w-[60ch] text-muted wrap-anywhere">{detail(delivery)}</p>
              </div>
              <div className="flex min-w-0 flex-col gap-0.5 max-lg:col-start-1">
                <span>{delivery.recipient_name}</span>
                <span className="text-muted wrap-anywhere">{destination(delivery)}</span>
              </div>
              <div className="flex flex-col items-end gap-1 max-lg:col-start-2 max-lg:row-start-1 lg:items-start">
                <Pill tone={states[delivery.state].tone}>{states[delivery.state].label}</Pill>
                <span className="whitespace-nowrap text-muted">{attemptsText(delivery.attempts)}</span>
              </div>
              <span className="whitespace-nowrap text-muted max-lg:col-start-1 lg:text-right">
                {formatDateTime(delivery.created_at)}
              </span>
            </li>
          ))}
        </ul>
      )}
      {found.length <= shown ? null : (
        <div className="flex justify-center">
          <Button
            onClick={() => {
              setShown((now) => now + SHOWN);
            }}
          >
            Show more
          </Button>
        </div>
      )}
    </div>
  );
}

export default function DeliveriesPage() {
  const deliveries = useQuery(deliveriesQuery);
  const emailOff = useQuery(preferencesQuery).data?.email_ready === false;
  return (
    <>
      <PageHead
        title="Sent notifications"
        subtitle="The 200 most recent. If email or Teams is down, sending is tried again for about 50 minutes."
      />
      {emailOff ? (
        <section role="status" className="rounded-lg bg-warn-bg px-6 py-4">
          <p className="text-base font-medium text-warn">Email is not set up, so nothing is sent by email.</p>
          <p className="mt-1 text-sm text-text">
            People still find these messages under My messages. Ask IT to add the mail server to the server configuration.
          </p>
        </section>
      ) : null}
      <QueryStatus
        query={deliveries}
        loading="Loading the notification log"
        failure="The notification log could not be loaded"
      >
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No notifications have been sent yet"
              detail="Each notification appears here with where it went and whether it arrived."
            />
          ) : (
            <Log list={list} />
          )
        }
      </QueryStatus>
    </>
  );
}
