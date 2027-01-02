import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { liveClassesQuery, teachingCohortsQuery, type ClassSummary } from './api';
import { span } from './moments';

interface ClassGroupProps {
  title: string;
  classes: readonly ClassSummary[];
  batches: ReadonlyMap<string, string>;
}

function ClassGroup({ title, classes, batches }: ClassGroupProps) {
  if (classes.length === 0) {
    return null;
  }
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-lg font-medium tracking-tight text-ink">{title}</h2>
      <ul aria-label={title} className="flex flex-col gap-2">
        {classes.map((item, index) => {
          const batch = item.cohortId === null ? undefined : batches.get(item.cohortId);
          const when = span(item.startsAt, item.endsAt);
          return (
            <li
              key={item.reservationId}
              className={`flex flex-wrap items-center justify-between gap-x-6 gap-y-3 rounded-lg px-6 py-4 ${item.running ? 'bg-bg shadow-cell-active' : 'bg-bg shadow-cell'}`}
            >
              <div className="flex min-w-0 flex-col gap-0.5">
                <div className="flex flex-wrap items-center gap-x-3 gap-y-1">
                  <Link
                    to={`/planner/live/${item.reservationId}`}
                    className="text-md font-medium tracking-tight text-ink no-underline hover:text-action"
                  >
                    {item.title}
                  </Link>
                  {item.running ? <Pill tone="ok">Running</Pill> : null}
                </div>
                <p className="text-sm text-muted">{batch === undefined ? when : `${batch}, ${when}`}</p>
              </div>
              <ButtonLink
                variant={item.running && index === 0 ? 'primary' : 'secondary'}
                to={`/planner/live/${item.reservationId}`}
                aria-label={`Open ${item.title}`}
              >
                Open class
              </ButtonLink>
            </li>
          );
        })}
      </ul>
    </section>
  );
}

export default function LiveClassesPage() {
  const classes = useQuery(liveClassesQuery);
  const cohorts = useQuery(teachingCohortsQuery);
  const batches = new Map((cohorts.data ?? []).map((item) => [item.id, item.name]));
  const now = new Date().getTime();
  const ended = (item: ClassSummary) => !item.running && Date.parse(item.endsAt) <= now;
  return (
    <>
      <PageHead title="Live class" subtitle="Your booked labs, from last week to two weeks ahead." />
      <QueryStatus query={classes} loading="Loading your labs" failure="Your labs could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No booked labs"
              detail="A lab you book appears here, ready to run live."
              action={
                <ButtonLink variant="primary" to="/planner/booking">
                  Book a lab
                </ButtonLink>
              }
            />
          ) : (
            <div className="flex flex-col gap-10">
              <ClassGroup title="Now" classes={list.filter((item) => item.running)} batches={batches} />
              <ClassGroup
                title="Coming up"
                classes={list.filter((item) => !item.running && !ended(item))}
                batches={batches}
              />
              <ClassGroup title="Finished" classes={list.filter(ended)} batches={batches} />
            </div>
          )
        }
      </QueryStatus>
    </>
  );
}
