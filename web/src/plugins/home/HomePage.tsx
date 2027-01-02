import { useId, type ReactNode } from 'react';
import { accountPath } from '../../shell/navMap';
import { useWorkspace } from '../../shell/workspace';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { StudentNoBatch } from '../../shell/NoBatch';
import { HomeHero } from './HomeHero';
import { ClassSetupGuide, StudentLabGuide, TeachingGuide } from './Guides';
import {
  AlertsCard,
  BackupWarning,
  EmailWarning,
  HomeWarnings,
  StudioAtAGlance,
  ConnectionsCard,
  EndorsementsCard,
  GpusCard,
  GradingCard,
  LabsToPublishCard,
  MonitoringChecksCard,
  MyBookingsCard,
  MyGpuTimeCard,
  MyGradesCard,
  MyJobsCard,
  MyLabsCard,
  MyRunsCard,
  NextClassCard,
  RequestsCard,
  TrainingQueueCard,
} from './TaskCards';
import { TaskLayout } from './TaskCard';
import { audienceOf, type Audience } from '../../shell/audience';

interface Block {
  role: string;
  title: string;
  guide: ReactNode;
  cards: readonly ReactNode[];
}

function HomeBlock({ title, guide, cards, rows }: Omit<Block, 'role'> & { rows: boolean }) {
  const titleId = useId();
  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-5 has-data-[rows=only]:has-[[data-rows]:empty]:hidden">
      <h2 id={titleId} className="text-lg font-medium tracking-tight text-ink">
        {title}
      </h2>
      {guide}
      {cards.length === 0 ? null : rows ? (
        <TaskLayout.Provider value="rows">
          <div
            data-rows={guide === null ? 'only' : 'more'}
            className="divide-y divide-line/70 empty:hidden overflow-hidden rounded-lg bg-bg shadow-cell"
          >
            {cards}
          </div>
        </TaskLayout.Provider>
      ) : (
        <div className="grid grid-cols-[repeat(auto-fit,minmax(min(20rem,100%),1fr))] gap-5">{cards}</div>
      )}
    </section>
  );
}

function byRoles(roles: readonly string[]) {
  const rank = (block: Block) => {
    const held = roles.indexOf(block.role);
    return held === -1 ? roles.length : held;
  };
  return (left: Block, right: Block) => rank(left) - rank(right);
}

function blocksFor(open: (path: string) => boolean, audience: Audience, teaches: boolean): Block[] {
  const learning: Block = {
    role: 'Student',
    title: 'Your learning',
    guide: open('/labs') ? (
      <div key="guide" className="flex flex-col gap-4 empty:hidden">
        {audience === 'student' ? <StudentNoBatch /> : <StudentLabGuide gradingOpen={open('/grading')} />}
      </div>
    ) : null,
    cards: [
      open('/labs') ? <MyLabsCard key="labs" /> : null,
      open('/gpu-hours') && audience === 'student' ? <MyGpuTimeCard key="gpu-time" /> : null,
      open('/grading') ? <MyGradesCard key="grades" /> : null,
    ].filter((card) => card !== null),
  };
  const teaching: Block = {
    role: 'Faculty',
    title: 'Your teaching',
    guide: open('/teaching/labs') && teaches ? (
      <TeachingGuide key="guide" libraryOpen={open('/teaching/library')} gradingOpen={open('/grading/review')} />
    ) : null,
    cards: [
      open('/grading/review') ? <GradingCard key="grading" /> : null,
      open('/teaching/labs') ? <LabsToPublishCard key="labs" libraryOpen={open('/teaching/library')} /> : null,
      open('/teaching/labs') ? <NextClassCard key="class" /> : null,
      open('/endorse-hours') ? <EndorsementsCard key="endorse" /> : null,
    ].filter((card) => card !== null),
  };
  const research: Block = {
    role: 'Researcher',
    title: 'Your projects',
    guide: null,
    cards: [
      open('/research') ? <MyBookingsCard key="bookings" /> : null,
      open('/experiments') ? <MyJobsCard key="jobs" /> : null,
      open('/finetune') ? <MyRunsCard key="runs" /> : null,
    ].filter((card) => card !== null),
  };
  const running: Block = {
    role: 'Admin',
    title: 'Running the studio',
    guide: open('/admin/users') && open('/admin/batches') ? <ClassSetupGuide key="guide" signInOpen={open('/admin/settings/sign-in')} /> : null,
    cards: [
      open('/admin/requests') ? <RequestsCard key="requests" /> : null,
      open('/admin/monitoring') ? <GpusCard key="gpus" /> : null,
      open('/admin/monitoring') ? <AlertsCard key="alerts" /> : null,
      open('/admin/settings/connections') ? <ConnectionsCard key="connections" /> : null,
      open('/clusterops') ? <MonitoringChecksCard key="checks" /> : null,
      open('/admin/training-queue') ? <TrainingQueueCard key="queue" /> : null,
    ].filter((card) => card !== null),
  };
  const management: Block = {
    role: 'Management',
    title: 'Studio at a glance',
    guide: open('/insights') ? <StudioAtAGlance key="glance" /> : null,
    cards: [],
  };
  return [learning, teaching, research, running, management].filter((block) => block.guide !== null || block.cards.length > 0);
}

function workspaceName(roles: readonly string[]) {
  return roles.length === 0 ? 'Your workspace' : `${roles.join(' and ')} workspace`;
}

export default function HomePage() {
  const { person, sections, paths } = useWorkspace();
  const links = sections.flatMap((section) => section.links).filter((link) => link.path !== '/' && link.path !== accountPath);
  const openPaths = new Set([...paths].filter((path) => path !== '/' && path !== accountPath));
  const student = audienceOf(person.roles) === 'student';
  const firstName = person.display_name.trim().split(/\s+/).at(0) ?? person.display_name;
  const blocks = blocksFor((path) => openPaths.has(path), audienceOf(person.roles), person.roles.includes('Faculty') || !person.roles.includes('Admin')).sort(byRoles(person.roles));
  const [firstLink] = links;
  return (
    <>
      <PageHead title={`Welcome, ${firstName}`} {...(student ? {} : { subtitle: workspaceName(person.roles) })} />
      {['/admin/monitoring', '/admin/notifications/deliveries', '/admin/backups'].some((path) => openPaths.has(path)) ? (
        <div className="mb-4 flex flex-col gap-2">
          {openPaths.has('/admin/monitoring') ? <HomeWarnings /> : null}
          {openPaths.has('/admin/backups') ? <BackupWarning /> : null}
          {openPaths.has('/admin/notifications/deliveries') ? <EmailWarning /> : null}
        </div>
      ) : null}
      <HomeHero roles={person.roles} open={(path) => openPaths.has(path)} links={links} />
      {blocks.length > 0 ? (
        blocks.map((block) => <HomeBlock key={block.title} title={block.title} guide={block.guide} cards={block.cards} rows={!student} />)
      ) : firstLink === undefined ? (
        <EmptyState
          title="No studio areas are open to you yet"
          detail={
            audienceOf(person.roles) === 'student'
              ? 'Labs, GPU booking and the other areas of REVA AI Studio appear here once your faculty member or the AI Lab administrators give your account a role.'
              : 'The areas of REVA AI Studio you can use appear here once the AI Lab administrators give your account a role.'
          }
        />
      ) : (
        <EmptyState
          title="Nothing needs you right now"
          detail="When you have labs, classes, bookings or requests, they show up here. Everything you can open is in the menu."
          action={
            <ButtonLink variant="primary" to={firstLink.path}>
              {`Open ${firstLink.label}`}
            </ButtonLink>
          }
        />
      )}
    </>
  );
}
