import { useQuery } from '@tanstack/react-query';
import { useEffect, useState, type ReactNode } from 'react';
import type { WorkspaceLink } from '../../shell/workspace';
import { Link } from 'react-router';
import { courseOrder } from '../../shell/programme';
import { ButtonLink } from '../../ui/Button';
import { DotArt } from '../../ui/DotArt';
import { Icon } from '../../ui/Icon';
import { LabCover } from '../../ui/LabCover';
import { plural, when } from './format';
import { homeQueries } from './homeQueries';
import { NextTurnCard } from './NextTurnCard';
import { toReview } from './toReview';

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
  cover?: { lab: string; title: string };
  children?: ReactNode;
}

function Hero({ label, eyebrow, title, detail, action, cover, children }: HeroProps) {
  return (
    <section
      aria-label={label}
      className={`relative isolate overflow-hidden rounded-panel bg-ink text-bg shadow-raised motion-safe:animate-fade-in ${cover === undefined ? '' : 'grid lg:grid-cols-[1fr_1.1fr]'}`}
    >
      {cover === undefined ? (
        <div aria-hidden="true" className="absolute inset-y-0 right-0 -z-10 w-3/5 mask-l-from-30% opacity-70 max-sm:w-full max-sm:opacity-25">
          <DotArt across={44} down={20} seed={label.length} />
        </div>
      ) : null}
      <div className={`flex flex-col gap-8 px-6 py-8 sm:px-10 sm:py-10 ${cover === undefined ? '' : 'justify-between lg:min-h-80'}`}>
        <div className={cover === undefined ? 'flex flex-wrap items-center justify-between gap-6' : 'flex flex-1 flex-col items-start justify-between gap-8'}>
          <div className="flex min-w-0 flex-col gap-2">
            <p className="text-sm font-medium text-brand-2">{eyebrow}</p>
            <p className="text-2xl font-medium tracking-[-0.035em] text-bg">{title}</p>
            <p className="max-w-prose text-md text-line-strong">{detail}</p>
          </div>
          {action === undefined ? null : (
            <ButtonLink variant="primary" to={action.to}>
              {action.label}
            </ButtonLink>
          )}
        </div>
        {children}
      </div>
      {cover === undefined ? null : (
        <div className="min-h-44 max-lg:order-first max-lg:h-44">
          <LabCover lab={cover.lab} title={cover.title} />
        </div>
      )}
    </section>
  );
}

function Figure({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex flex-col gap-1">
      <dt className="text-sm text-line-strong">{label}</dt>
      <dd className="m-0 text-2xl font-medium tracking-tight text-bg tabular-nums">{value}</dd>
    </div>
  );
}

function shown(value: number | undefined) {
  return value === undefined ? '–' : String(value);
}

function StudentHero() {
  const now = useNow();
  const labs = useQuery(homeQueries.assignedLabs);
  const all = labs.data?.labs;
  const next = all
    ?.filter((lab) => lab.status === 'not_started')
    .sort(courseOrder)[0];
  const handedIn = all?.filter((lab) => lab.status === 'submitted' || lab.status === 'graded').length ?? 0;
  if (all === undefined && labs.isError) {
    return (
      <Hero
        label="Your next lab"
        eyebrow="Your next lab"
        title="Your labs could not be loaded"
        detail="Check your connection, then open your labs."
        action={{ label: 'Open my labs', to: '/labs' }}
      />
    );
  }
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
            : `${plural(handedIn, 'lab', 'labs')} handed in.`
        }
        action={{ label: 'Open my labs', to: '/labs' }}
      />
    );
  }
  const late = Date.parse(next.due_at) < now;
  return (
    <Hero
      label="Your next lab"
      eyebrow={late ? 'Past due' : 'Your next lab'}
      title={next.title}
      detail={late ? `Was due ${when(next.due_at)}. You can still submit it, marked late.` : `Due ${when(next.due_at)}`}
      action={{ label: 'Open this lab', to: `/labs/${next.assignment_id}` }}
      cover={{ lab: next.lab_id, title: next.title }}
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
  const toGrade = grading.data?.assignments.reduce((sum, row) => sum + toReview(row), 0);
  const live = next !== undefined && Date.parse(next.starts_at) <= now;
  return (
    <Hero
      label="Your next class"
      eyebrow={live ? 'On now' : 'Your next class'}
      title={next === undefined ? (coming === undefined ? (slots.isError ? 'Your classes could not be loaded' : 'Loading your classes…') : 'No class booked') : next.name}
      detail={
        next === undefined
          ? 'Book a class when you publish a lab.'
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
      <dl className="flex flex-wrap gap-x-14 gap-y-5">
        <Figure label="Classes in the next 7 days" value={shown(week)} />
        <Figure label="Classes booked" value={shown(coming?.length)} />
        {gradingOpen ? <Figure label="Submissions to review" value={shown(toGrade)} /> : null}
      </dl>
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
            : requestsOpen && waiting === undefined
              ? approvals.isError
                ? 'Requests could not be loaded'
                : 'Checking for requests…'
              : 'Nothing is waiting for you'
      }
      detail={
        waiting !== undefined && waiting > 0
          ? 'People asked for GPU time. Approve or turn down each request.'
          : approvals.isError
            ? 'Check your connection, or open Approvals to try again.'
            : 'New requests for GPU time appear here.'
      }
      action={
        waiting !== undefined && waiting > 0
          ? { label: 'Review requests', to: '/admin/requests' }
          : noBatch
            ? { label: 'Open batches', to: '/admin/batches' }
            : undefined
      }
    >
      <dl className="flex flex-wrap gap-x-14 gap-y-5">
        <Figure label="People" value={shown(users.data?.users.length)} />
        <Figure label="Batches" value={shown(batches.data?.cohorts.length)} />
        {requestsOpen ? <Figure label="Requests waiting" value={shown(waiting)} /> : null}
      </dl>
    </Hero>
  );
}

function ResearcherHero({ links }: { links: readonly WorkspaceLink[] }) {
  return (
    <Hero label="Start here" eyebrow="Research" title="What are you working on?" detail="Pick up your work, or start something new.">
      <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        {links.slice(0, 6).map((link) => (
          <li key={link.path}>
            <Link
              to={link.path}
              className="flex h-14 items-center gap-3 rounded-box bg-bg px-4 text-base font-medium text-ink no-underline shadow-cell hover:text-action"
            >
              <Icon name={link.icon} />
              <span className="mr-auto">{link.label}</span>
              <Icon name="forward" size={14} />
            </Link>
          </li>
        ))}
      </ul>
    </Hero>
  );
}

interface HomeHeroProps {
  roles: readonly string[];
  open: (path: string) => boolean;
  links: readonly WorkspaceLink[];
}

export function HomeHero({ roles, open, links }: HomeHeroProps) {
  if (roles.includes('Admin') && open('/admin/users') && open('/admin/batches')) {
    return <AdminHero requestsOpen={open('/admin/requests')} />;
  }
  if (roles.includes('Faculty') && open('/teaching/labs')) {
    return <FacultyHero gradingOpen={open('/grading/review')} />;
  }
  if (roles.includes('Researcher') && links.length > 0 && !roles.some((role) => role === 'Admin' || role === 'Faculty')) {
    return <ResearcherHero links={links} />;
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
