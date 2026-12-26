import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { cardApi, cardMenuQuery, type CardChoice, type CardSize } from './api';
import { refusalMessage } from './useHolderDesk';

const HALF_HOUR = 30 * 60 * 1000;

function toInstant(local: string): string | null {
  const parsed = new Date(local);
  return local === '' || Number.isNaN(parsed.getTime()) ? null : parsed.toISOString();
}

function toLocalInput(instant: string): string {
  const at = new Date(instant);
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${String(at.getFullYear())}-${pad(at.getMonth() + 1)}-${pad(at.getDate())}T${pad(at.getHours())}:${pad(at.getMinutes())}`;
}

function when(instant: string): string {
  return new Date(instant).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
}

function note(choice: CardChoice): string {
  if (!choice.greyed) {
    return 'Available';
  }
  return choice.answer === 'next_slot' && choice.starts_at !== undefined
    ? `Next feasible slot ${when(choice.starts_at)}`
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
    <div className="flex flex-col gap-1">
      <Button
        variant={chosen ? 'primary' : 'secondary'}
        disabled={choice.greyed}
        aria-pressed={chosen}
        onClick={() => {
          onChoose(choice.size_gb);
        }}
      >
        {`${String(choice.size_gb)} GB`}
      </Button>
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

export function CardBooking() {
  const [from, setFrom] = useState('');
  const [to, setTo] = useState('');
  const [size, setSize] = useState<CardSize | null>(null);
  const show = useToasts((state) => state.show);
  const client = useQueryClient();
  const startsAt = toInstant(from);
  const endsAt = toInstant(to);
  const menu = useQuery({
    ...cardMenuQuery(startsAt ?? '', endsAt ?? ''),
    enabled: startsAt !== null && endsAt !== null && endsAt > startsAt,
  });
  const book = useMutation({
    mutationFn: (chosen: CardSize) => cardApi.book(chosen, startsAt ?? '', endsAt ?? ''),
    onSuccess: (hold) => {
      show(`Booked ${String(hold.size_gb)} GB on card ${hold.card} from ${when(hold.starts_at)}.`, 'ok');
      setSize(null);
      void client.invalidateQueries({ queryKey: ['booking', 'cards'] });
    },
    onError: (error) => {
      show(refusalMessage(error), 'err');
    },
  });
  const sizes = menu.data?.sizes ?? [];
  const [earliest] = useState(() => toLocalInput(new Date(Date.now() + HALF_HOUR).toISOString()));
  return (
    <Panel
      title="Book a share of a GPU card"
      description="A card is re-sliced for you, so a booking starts at least half an hour from now. Pick the times to see the sizes; ones that cannot be honoured are greyed out."
    >
      <div className="flex flex-col gap-4 p-4">
        <div className="grid gap-3 sm:grid-cols-2">
          <Field label="From">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                min={earliest}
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
                min={from === '' ? earliest : from}
                step={HALF_HOUR / 1000}
                value={to}
                onChange={(event) => {
                  setTo(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        {menu.isError ? <p className="text-sm text-err">{refusalMessage(menu.error)}</p> : null}
        {sizes.length === 0 ? (
          <p className="text-sm text-muted">Choose From and Until to see which sizes are free then.</p>
        ) : (
          <div role="group" aria-label="GPU share size" className="grid gap-3 sm:grid-cols-3">
            {sizes.map((choice) => (
              <SizeButton
                key={choice.size_gb}
                choice={choice}
                chosen={size === choice.size_gb}
                onChoose={setSize}
                onMove={(nextFrom, nextTo) => {
                  setFrom(toLocalInput(nextFrom));
                  setTo(toLocalInput(nextTo));
                }}
              />
            ))}
          </div>
        )}
        <div>
          <Button
            variant="primary"
            disabled={size === null || book.isPending}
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
