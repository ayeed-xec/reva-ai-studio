import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Pill } from '../../ui/Pill';
import { CancelDialog } from './CancelDialog';
import { LabPlanDialog } from './LabPlanDialog';
import { calendarQuery, stateLabels, type Cohort, type Reservation } from './api';
import { span } from './moments';
import { stateTones } from './stateTones';

const DAY_MS = 24 * 60 * 60 * 1000;
const DAYS_AHEAD = 210;
const SHOWN = 6;

function isOpen(item: Reservation) {
  return item.state === 'requested' || item.state === 'confirmed';
}

export function BookedLabs({ cohorts }: { cohorts: readonly Cohort[] }) {
  const [now] = useState(() => Date.now());
  const calendar = useQuery(
    calendarQuery(new Date(now).toISOString(), new Date(now + DAYS_AHEAD * DAY_MS).toISOString()),
  );
  const [all, setAll] = useState(false);
  const [cancelling, setCancelling] = useState<Reservation | null>(null);
  const [planning, setPlanning] = useState<Reservation | null>(null);
  const batches = new Map(cohorts.map((cohort) => [cohort.id, cohort.name]));
  return (
    <section aria-label="Booked labs" className="flex flex-col gap-4">
      <h2 className="text-lg font-medium tracking-tight text-ink">Booked labs</h2>
      <QueryStatus query={calendar} loading="Loading your booked labs" failure="Your booked labs could not be loaded">
        {(list) => {
          const mine = list.filter(
            (item) => item.kind === 'lab' && isOpen(item) && item.cohortId !== null && batches.has(item.cohortId),
          );
          const shown = all ? mine : mine.slice(0, SHOWN);
          if (mine.length === 0) {
            return <p className="text-sm text-muted">No lab is booked for your batches yet.</p>;
          }
          return (
            <>
              <ul aria-label="Booked labs" className="flex flex-col divide-y divide-line rounded-lg bg-bg shadow-cell">
                {shown.map((item) => {
                  const started = Date.parse(item.startsAt) <= now;
                  return (
                    <li key={item.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 px-6 py-4">
                      <div className="flex min-w-0 flex-col gap-0.5">
                        <p className="flex flex-wrap items-center gap-x-3 gap-y-1 text-base font-medium text-ink">
                          {item.title}
                          <Pill tone={stateTones[item.state]}>{stateLabels[item.state]}</Pill>
                        </p>
                        <p className="text-sm text-muted">
                          {`${batches.get(item.cohortId ?? '') ?? ''}, ${span(item.startsAt, item.endsAt)}`}
                        </p>
                      </div>
                      {started ? (
                        <span className="text-sm text-muted">Started</span>
                      ) : (
                        <div className="flex gap-2">
                          {item.state === 'confirmed' ? (
                            <Button
                              aria-label={`GPU turns of ${item.title}, ${span(item.startsAt, item.endsAt)}`}
                              onClick={() => {
                                setPlanning(item);
                              }}
                            >
                              GPU turns
                            </Button>
                          ) : null}
                          <Button
                            aria-label={`Cancel ${item.title}, ${span(item.startsAt, item.endsAt)}`}
                            onClick={() => {
                              setCancelling(item);
                            }}
                          >
                            Cancel
                          </Button>
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
              {mine.length <= SHOWN ? null : (
                <div>
                  <Button
                    aria-expanded={all}
                    onClick={() => {
                      setAll(!all);
                    }}
                  >
                    {all ? 'Show fewer' : `Show all ${String(mine.length)}`}
                  </Button>
                </div>
              )}
              {cancelling === null ? null : (
                <CancelDialog
                  item={cancelling}
                  series={mine.filter(
                    (item) =>
                      cancelling.seriesId !== null &&
                      item.seriesId === cancelling.seriesId &&
                      Date.parse(item.startsAt) > now,
                  )}
                  detail="Students with a GPU turn in it are told, with your reason."
                  onClose={() => {
                    setCancelling(null);
                  }}
                />
              )}
            </>
          );
        }}
      </QueryStatus>
      {planning === null ? null : (
        <LabPlanDialog
          id={planning.id}
          title={planning.title}
          onClose={() => {
            setPlanning(null);
          }}
        />
      )}
    </section>
  );
}
