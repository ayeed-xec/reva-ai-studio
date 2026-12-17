import { useQuery } from '@tanstack/react-query';
import { useEffect, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import type { WorkspaceLink } from '../../shell/workspace';
import { ButtonLink } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { plural, when } from './format';
import { homeQueries } from './homeQueries';
import { NextTurnCard } from './NextTurnCard';

function useNow() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const tick = window.setInterval(() => {
      setNow(Date.now());
    }, 60_000);
    return () => {
      window.clearInterval(tick);
    };
  }, []);
  return now;
}

interface HeroProps {
  label: string;
  eyebrow: string;
  title: string;
  detail: string;
  action?: { label: string; to: string } | undefined;
  children?: ReactNode;
}

function Hero({ label, eyebrow, title, detail, action, children }: HeroProps) {
  return (
    <section
      aria-label={label}
      className="flex flex-col gap-4 rounded-lg border border-line bg-bg p-5 shadow-card motion-safe:animate-fade-in"
    >
      <div className="flex flex-wrap items-center justify-between gap-4 border-l-3 border-brand pl-4">
        <div className="flex min-w-0 flex-col gap-1">
          <p className="text-xs font-semibold tracking-wide text-action uppercase">{eyebrow}</p>
          <p className="text-lg font-semibold text-ink">{title}</p>
          <p className="max-w-prose text-sm text-muted">{detail}</p>
        </div>
        {action === undefined ? null : (
          <ButtonLink variant="primary" to={action.to}>
            {action.label}
          </ButtonLink>
        )}
      </div>
      {children}
    </section>
  );
}

function shown(value: number | undefined) {
  return value === undefined ? '–' : String(value);
}

function StudentHero() {
  const labs = useQuery(homeQueries.assignedLabs);
  const all = labs.data?.labs;
  const next = all
    ?.filter((lab) => lab.status === 'not_started')
    .sort((left, right) => Date.parse(left.due_at) - Date.parse(right.due_at))[0];
  const handedIn = all?.filter((lab) => lab.status === 'submitted' || lab.status === 'graded').length ?? 0;
  if (all === undefined) {
    return <Hero label="Your next lab" eyebrow="Your next lab" title="Loading your labs…" detail="Your next lab appears here." />;
  }
  if (next === undefined) {
    return (
      <Hero
        label="Your next lab"
        eyebrow="Your next lab"
        title={all.length === 0 ? 'No labs yet' : 'You are all caught up'}
        detail={
          all.length === 0
            ? 'When your faculty publishes a lab to your batch, it shows up here.'
            : `All ${plural(handedIn, 'lab is', 'labs are')} handed in. Open My labs to look back at your work.`
        }
        action={{ label: 'Open my labs', to: '/labs' }}
      />
    );
  }
  return (
    <Hero
      label="Your next lab"
      eyebrow="Your next lab"
      title={next.title}
      detail={`Due ${when(next.due_at)} · ${next.batch_name}`}
      action={{ label: 'Open this lab', to: `/labs/${next.assignment_id}` }}
    />
  );
}

function FacultyHero({ gradingOpen }: { gradingOpen: boolean }) {
  const slots = useQuery(homeQueries.classSlots);
  const grading = useQuery({ ...homeQueries.gradingQueue, enabled: gradingOpen });
  const now = useNow();
  const coming = slots.data?.class_slots
    .filter((slot) => Date.parse(slot.ends_at) > now)
    .sort((left, right) => Date.parse(left.starts_at) - Date.parse(right.starts_at));
  const next = coming?.[0];
  const week = coming?.filter((slot) => Date.parse(slot.starts_at) < now + 7 * 24 * 60 * 60 * 1000).length;
  const toGrade = grading.data?.assignments.reduce((sum, row) => sum + row.waiting, 0);
  const live = next !== undefined && Date.parse(next.starts_at) <= now;
  return (
    <Hero
      label="Your next class"
      eyebrow={live ? 'On now' : 'Your next class'}
      title={next === undefined ? (coming === undefined ? 'Loading your classes…' : 'No class booked') : next.name}
      detail={
        next === undefined
          ? 'Book a class when you publish a lab; it shows up here.'
          : live
            ? `Started ${when(next.starts_at)}`
            : when(next.starts_at)
      }
      action={
        next === undefined
          ? { label: 'Open my labs', to: '/teaching/labs' }
          : { label: live ? 'Open the live class' : 'Open the class page', to: `/teaching/class-sessions/${next.id}/live` }
      }
    >
      <KpiRow>
        <Kpi label="Classes in the next 7 days" value={shown(week)} />
        <Kpi label="Classes booked" value={shown(coming?.length)} />
        {gradingOpen ? <Kpi label="Submissions to grade" value={shown(toGrade)} /> : null}
      </KpiRow>
    </Hero>
  );
}

function AdminHero({ requestsOpen }: { requestsOpen: boolean }) {
  const users = useQuery(homeQueries.users);
  const batches = useQuery(homeQueries.batches);
  const approvals = useQuery({ ...homeQueries.approvals, enabled: requestsOpen });
  const waiting = approvals.data?.requests.filter(
    (request) => request.status === 'pending' || request.status === 'endorsed',
  ).length;
  const noBatch = batches.data?.cohorts.length === 0;
  return (
    <Hero
      label="Today in the studio"
      eyebrow="Today"
      title={
        waiting !== undefined && waiting > 0
          ? `${plural(waiting, 'request is', 'requests are')} waiting for you`
          : noBatch
            ? 'Set up your first batch'
            : 'The studio is running'
      }
      detail={
        waiting !== undefined && waiting > 0
          ? 'People asked for GPU time. Approve or turn down each request.'
          : 'Nothing is waiting for a decision. The cards below show the GPUs, alerts and connections.'
      }
      action={
        waiting !== undefined && waiting > 0
          ? { label: 'Review requests', to: '/admin/requests' }
          : noBatch
            ? { label: 'Open batches', to: '/admin/batches' }
            : undefined
      }
    >
      <KpiRow>
        <Kpi label="People" value={shown(users.data?.users.length)} />
        <Kpi label="Batches" value={shown(batches.data?.cohorts.length)} />
        {requestsOpen ? <Kpi label="Requests waiting" value={shown(waiting)} /> : null}
      </KpiRow>
    </Hero>
  );
}

export function HomeHero({ roles, open }: { roles: readonly string[]; open: (path: string) => boolean }) {
  if (roles.includes('Admin') && open('/admin/users') && open('/admin/batches')) {
    return <AdminHero requestsOpen={open('/admin/requests')} />;
  }
  if (roles.includes('Faculty') && open('/teaching/labs')) {
    return <FacultyHero gradingOpen={open('/grading/review')} />;
  }
  if (open('/labs') && !roles.includes('Faculty') && !roles.includes('Admin')) {
    return (
      <>
        <StudentHero />
        <NextTurnCard />
      </>
    );
  }
  return null;
}

export function QuickLinks({ links }: { links: readonly WorkspaceLink[] }) {
  if (links.length === 0) {
    return null;
  }
  return (
    <nav aria-label="Quick links" className="flex flex-col gap-3">
      <p aria-hidden="true" className="text-xs font-semibold tracking-wide text-muted uppercase">Quick links</p>
      <ul className="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(180px,1fr))] gap-2 p-0">
        {links.slice(0, 8).map((link) => (
          <li key={link.path}>
            <Link
              to={link.path}
              className="flex items-center gap-2.5 rounded-box border border-line bg-bg px-3 py-2.5 text-sm font-medium text-ink no-underline shadow-card hover:border-line-strong hover:bg-hover"
            >
              <span className="text-muted">
                <Icon name={link.icon} />
              </span>
              {link.label}
            </Link>
          </li>
        ))}
      </ul>
    </nav>
  );
}
