import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef } from 'react';
import { Link } from 'react-router';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { Button } from '../../ui/Button';
import { formatDateTime } from '../../ui/formatDate';
import { useToasts } from '../../ui/toasts';

export type NotebookSeat = components['schemas']['NotebookSeat'];
export type NotebookSection = components['schemas']['NotebookSection'];

export const SEAT_EVERY_MS = 30_000;

function seatKey(lab: string) {
  return ['notebooks', lab, 'seat'] as const;
}

export function seatQuery(lab: string) {
  return {
    queryKey: seatKey(lab),
    queryFn: () =>
      answerOf(studioApi.POST('/api/notebooks/labs/{lab}/seat', { params: { path: { lab } } })),
    refetchInterval: SEAT_EVERY_MS,
    retry: false,
  };
}

function time(value: string | null | undefined): string {
  return value === null || value === undefined ? '' : formatDateTime(value);
}

interface SeatPanelProps {
  lab: string;
  onSwitched?: (to: 'to_gpu' | 'to_cpu') => void;
}

export function SeatPanel({ lab, onSwitched }: SeatPanelProps) {
  const seat = useQuery(seatQuery(lab));
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const told = useRef<string | null>(null);
  const settle = (data: NotebookSeat) => {
    queryClient.setQueryData(seatKey(lab), data);
  };
  const giveBack = useMutation({
    mutationFn: () =>
      answerOf(studioApi.POST('/api/notebooks/labs/{lab}/seat/give-back', { params: { path: { lab } } })),
    onSuccess: (data) => {
      settle(data);
      show('Thanks. Your seat went to the next student waiting; your notebook is back on CPU.', 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const wait = useMutation({
    mutationFn: () => answerOf(studioApi.POST('/api/notebooks/labs/{lab}/seat/wait', { params: { path: { lab } } })),
    onSuccess: settle,
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  const switched = seat.data?.switched ?? null;
  useEffect(() => {
    if (switched === null) {
      return;
    }
    show(
      switched === 'to_gpu'
        ? 'Your GPU turn has started. Your notebook restarted on the GPU: your files are kept, variables are cleared, so run your cells again.'
        : 'Your GPU turn has ended. Your notebook is back on CPU with your files kept.',
      'info',
    );
    onSwitched?.(switched);
  }, [switched, show, onSwitched]);

  const notice = seat.data?.phase === 'notified' ? seat.data.starts_at : null;
  useEffect(() => {
    if (notice !== null && told.current !== notice) {
      told.current = notice;
      show(`Your GPU turn starts at ${time(notice)}. Save your work; the notebook switches to GPU then.`, 'info');
    }
  }, [notice, show]);

  if (seat.data === undefined) {
    return null;
  }
  const data = seat.data;
  if (data.phase === 'none' && data.lab_ends_at === null && data.message === null) {
    return null;
  }
  return (
    <section aria-label="GPU seat" className="flex flex-col gap-2 rounded-box bg-side px-4 py-3 text-sm">
      {data.message === null ? null : (
        <p role="alert" className="rounded-box bg-warn-bg px-3 py-2 text-warn">
          {data.message}
        </p>
      )}
      {data.phase === 'active' ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p role="status">
            You are on the GPU ({data.gpu_gb ?? 0} GB) until {time(data.ends_at)}. It returns to CPU then.
          </p>
          <Button
            onClick={() => {
              giveBack.mutate();
            }}
            disabled={giveBack.isPending}
          >
            Give my seat back
          </Button>
        </div>
      ) : null}
      {data.phase === 'notified' ? (
        <p role="status">
          Your GPU turn starts at {time(data.starts_at)}, in {data.notice_minutes} minutes or less. The same notebook switches
          to GPU: your files are kept and variables are cleared.
        </p>
      ) : null}
      {data.phase === 'planned' ? (
        <p role="status">
          Your notebook runs on CPU now. Your GPU turn is at {time(data.starts_at)}; you get a notice {data.notice_minutes}{' '}
          minutes before.
        </p>
      ) : null}
      {data.phase === 'waiting' ? <p role="status">You are waiting for a spare GPU seat. Keep working on CPU meanwhile.</p> : null}
      {data.phase === 'none' && data.lab_ends_at !== null ? (
        <div className="flex flex-wrap items-center justify-between gap-2">
          <p role="status">You have no GPU turn left in this lab. CPU experiments run now.</p>
          <Button
            onClick={() => {
              wait.mutate();
            }}
            disabled={wait.isPending}
          >
            Wait for a spare seat
          </Button>
        </div>
      ) : null}
      {data.phase === 'ended' ? (
        <p role="status">
          GPU access for this lab ended at {time(data.lab_ends_at)}.{' '}
          {data.editable ? 'Your work stays editable on CPU until the due date.' : 'The lab is past its due date; your work is kept.'}
        </p>
      ) : null}
      {data.phase === 'active' ? null : (
        <p className="text-muted">
          Need more GPU time?{' '}
          <Link to={data.practice_requests} className="text-action underline underline-offset-2">
            Send a practice request
          </Link>
        </p>
      )}
    </section>
  );
}

interface SectionsProps {
  sections: readonly NotebookSection[];
  selected: string | null;
  onSelect: (experiment: string) => void;
}

export function Sections({ sections, selected, onSelect }: SectionsProps) {
  return (
    <section aria-label="Experiments" className="flex flex-col gap-2 text-sm">
      <h3 className="text-sm font-semibold text-ink">Experiments</h3>
      <ol className="-mx-3 my-0 flex list-none flex-col gap-1 p-0">
        {sections.map((section) => (
          <li key={section.experiment}>
            <button
              type="button"
              aria-pressed={selected === section.experiment}
              onClick={() => {
                onSelect(section.experiment);
              }}
              className={`w-full rounded-box px-3 py-2 text-left ${
                selected === section.experiment ? 'bg-side' : 'hover:bg-side'
              }`}
            >
              <span className="font-medium text-ink">{section.heading}</span>
              <span className="ml-2 text-xs text-muted">{section.gpu ? 'GPU' : 'CPU'}</span>
              {section.aim === '' ? null : <span className="block text-muted">{section.aim}</span>}
            </button>
            {selected === section.experiment && section.instructions !== '' ? (
              <p className="mt-2 px-3 whitespace-pre-wrap text-text">{section.instructions}</p>
            ) : null}
          </li>
        ))}
      </ol>
    </section>
  );
}
