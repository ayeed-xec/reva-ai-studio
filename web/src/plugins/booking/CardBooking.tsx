import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { StudioApiError } from '../../api/client';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { cardApi, cardMenuQuery, type CardChoice, type CardSize } from './api';
import { holdSummary } from './CardHolds';
import { clockTime, dayOf } from './format';
import { refusalMessage } from './useHolderDesk';

const HALF_HOUR = 30 * 60 * 1000;

const HOUR = 2 * HALF_HOUR;
const STUDIO_OFFSET = '+05:30';
const STUDIO_OFFSET_MS = 11 * HALF_HOUR;

function toInstant(local: string): string | null {
  const parsed = new Date(`${local}${STUDIO_OFFSET}`);
  return local === '' || Number.isNaN(parsed.getTime()) ? null : parsed.toISOString();
}

function toLocalInput(instant: string | number): string {
  return new Date(new Date(instant).getTime() + STUDIO_OFFSET_MS).toISOString().slice(0, 16);
}

function firstTimes(now: number) {
  const from = Math.ceil((now + HALF_HOUR) / HALF_HOUR) * HALF_HOUR;
  return { from: toLocalInput(from), to: toLocalInput(from + HOUR) };
}

function when(instant: string): string {
  return `${dayOf(instant)}, ${clockTime(instant)}`;
}

function note(choice: CardChoice): string {
  if (!choice.greyed) {
    return 'Available';
  }
  return choice.answer === 'next_slot' && choice.starts_at !== undefined
    ? `Next free ${when(choice.starts_at)}`
    : 'Not available in the days open for booking';
}

interface SizeButtonProps {
  choice: CardChoice;
  chosen: boolean;
  onChoose: (size: CardSize) => void;
  onMove: (startsAt: string, endsAt: string) => void;
}

function SizeButton({ choice, chosen, onChoose, onMove }: SizeButtonProps) {
  const { starts_at: startsAt, ends_at: endsAt } = choice;
  return (
    <div className="flex flex-col items-start gap-2">
      <button
        type="button"
        disabled={choice.greyed}
        aria-pressed={chosen}
        onClick={() => {
          onChoose(choice.size_gb);
        }}
        className={`h-11 w-full rounded-box border px-4 text-left text-base font-medium disabled:cursor-not-allowed disabled:border-transparent disabled:bg-side disabled:text-muted ${chosen ? 'border-action bg-tint text-ink' : 'border-line-strong bg-bg text-ink hover:bg-side'}`}
      >
        {`${String(choice.size_gb)} GB`}
      </button>
      <p className="text-xs text-muted">{note(choice)}</p>
      {choice.greyed && startsAt !== undefined && endsAt !== undefined ? (
        <Button
          size="sm"
          onClick={() => {
            onMove(startsAt, endsAt);
          }}
        >
          Use that time
        </Button>
      ) : null}
    </div>
  );
}

function notOffered(error: Error | null): boolean {
  return error instanceof StudioApiError && (error.code === 'cards_not_lent' || error.status === 403);
}

export function CardBooking() {
  const [first] = useState(() => firstTimes(Date.now()));
  const [from, setFrom] = useState(first.from);
  const [to, setTo] = useState(first.to);
  const [size, setSize] = useState<CardSize | null>(null);
  const show = useToasts((state) => state.show);
  const client = useQueryClient();
  const startsAt = toInstant(from);
  const endsAt = toInstant(to);
  const ready = startsAt !== null && endsAt !== null && endsAt > startsAt;
  const offered = useQuery({
    ...cardMenuQuery(toInstant(first.from) ?? '', toInstant(first.to) ?? ''),
    staleTime: Infinity,
  });
  const menu = useQuery({ ...cardMenuQuery(startsAt ?? '', endsAt ?? ''), enabled: ready });
  const book = useMutation({
    mutationFn: (chosen: CardSize) => cardApi.book(chosen, startsAt ?? '', endsAt ?? ''),
    onSuccess: (hold) => {
      show(`Booked ${holdSummary(hold)}. It starts on its own.`, 'ok');
      setSize(null);
    },
    onError: (error) => {
      show(refusalMessage(error), 'err');
    },
    onSettled: () => client.invalidateQueries({ queryKey: ['booking'] }),
  });
  if (offered.isPending || notOffered(offered.error)) {
    return null;
  }
  const sizes = ready ? (menu.data?.sizes ?? []) : [];
  const free = sizes.some((choice) => choice.size_gb === size && !choice.greyed);
  const moveTo = (nextFrom: string, nextTo: string) => {
    setFrom(nextFrom);
    setTo(nextTo);
  };
  return (
    <Panel
      title="Book a share of a GPU card"
      description="Choose your own times and size. You need enough GPU time left to cover it. There is no check-in."
    >
      <div className="flex flex-col gap-5">
        <div className="grid gap-5 sm:grid-cols-2">
          <Field label="From">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                min={first.from}
                step={HALF_HOUR / 1000}
                value={from}
                onChange={(event) => {
                  setFrom(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Until">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                min={from === '' ? first.from : from}
                step={HALF_HOUR / 1000}
                value={to}
                onChange={(event) => {
                  setTo(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        {!ready ? (
          <p role="status" className="text-sm text-muted">
            {startsAt !== null && endsAt !== null
              ? 'Until must be later than From.'
              : 'Choose From and Until to see which sizes are free then.'}
          </p>
        ) : menu.isError ? (
          <p role="alert" className="text-sm text-err">
            {refusalMessage(menu.error)}
          </p>
        ) : menu.isPending ? (
          <p role="status" className="text-sm text-muted">
            Checking which sizes are free
          </p>
        ) : (
          <div role="group" aria-label="GPU share size" className="grid gap-3 sm:grid-cols-3">
            {sizes.map((choice) => (
              <SizeButton
                key={choice.size_gb}
                choice={choice}
                chosen={size === choice.size_gb && !choice.greyed}
                onChoose={setSize}
                onMove={(nextFrom, nextTo) => {
                  moveTo(toLocalInput(nextFrom), toLocalInput(nextTo));
                }}
              />
            ))}
          </div>
        )}
        <div className="flex justify-end">
          <Button
            disabled={!free || book.isPending}
            busy={book.isPending}
            onClick={() => {
              if (size !== null) {
                book.mutate(size);
              }
            }}
          >
            Book
          </Button>
        </div>
      </div>
    </Panel>
  );
}
