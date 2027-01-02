import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { courseNumber, courseOrder, subjects, topicOf, type Subject } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { LabCover } from '../../ui/LabCover';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Ring } from '../../ui/Ring';
import { Segmented } from '../../ui/Segmented';
import { EmptyState } from '../../ui/states';
import { assignedLabQuery, assignedLabsQuery, type AssignedLab } from './api';
import { dueIn, formatMoment, statusLabels } from './labels';

function DueDate({ lab }: { lab: AssignedLab }) {
  const due = dueIn(lab.due_at, new Date());
  const waiting = lab.status === 'not_started';
  return (
    <span className={`whitespace-nowrap ${due.soon && waiting ? 'font-medium text-warn' : ''}`}>
      {waiting ? due.label : `Due ${formatMoment(lab.due_at)}`}
    </span>
  );
}

function aboutOf(lab: AssignedLab) {
  const known = topicOf(lab.slug);
  return { topic: known?.topic, device: (known?.gpu ?? lab.rung === 'training_slice') ? 'GPU' : 'CPU' };
}

function UpNext({ lab }: { lab: AssignedLab }) {
  const summary = useQuery(assignedLabQuery(lab.assignment_id)).data?.summary ?? '';
  const { topic, device } = aboutOf(lab);
  return (
    <section aria-label="Up next" className="flex flex-col gap-7">
      <div className="aspect-[16/5] overflow-hidden rounded-panel">
        <LabCover lab={lab.lab_id} title={lab.title} />
      </div>
      <div className="flex flex-wrap items-end justify-between gap-x-10 gap-y-6">
        <div className="flex max-w-2xl flex-col gap-2">
          {topic === undefined ? null : <p className="text-sm text-muted">{topic}</p>}
          <h2 className="text-2xl font-medium tracking-[-0.035em]">
            <Link to={`/labs/${lab.assignment_id}`} className="text-ink no-underline hover:text-action">
              {lab.title}
            </Link>
          </h2>
          {summary === '' ? null : <p className="text-md text-muted">{summary}</p>}
        </div>
        <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
          <p className="flex gap-4 text-sm text-muted">
            <span>{device}</span>
            <DueDate lab={lab} />
          </p>
          <ButtonLink variant="primary" to={`/notebooks/${lab.lab_id}`} aria-label={`Open notebook for ${lab.title}`}>
            Open notebook
          </ButtonLink>
        </div>
      </div>
    </section>
  );
}

function LabCard({ lab, number }: { lab: AssignedLab; number: number | null }) {
  const { topic, device } = aboutOf(lab);
  return (
    <li className="group relative flex flex-col gap-3.5">
      <div className="relative aspect-[16/9] overflow-hidden rounded-lg">
        <div className="size-full motion-safe:transition-transform motion-safe:duration-500 motion-safe:group-hover:scale-[1.04]">
          <LabCover lab={lab.lab_id} title={lab.title} />
        </div>
        {lab.status === 'not_started' ? null : (
          <span className="absolute top-3 left-3">
            <Pill tone={statusLabels[lab.status].tone}>{statusLabels[lab.status].label}</Pill>
          </span>
        )}
      </div>
      <div className="flex items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          {number === null ? null : <span className="text-sm text-muted">{`Lab ${String(number)}`}</span>}
          <Link to={`/labs/${lab.assignment_id}`} className="text-md font-medium tracking-tight text-ink no-underline hover:text-action">
            {lab.title}
          </Link>
          {topic === undefined ? null : <p className="text-sm text-text">{topic}</p>}
          <p className="flex gap-4 text-sm text-muted">
            <span>{device}</span>
            <DueDate lab={lab} />
          </p>
        </div>
        <Link
          to={`/notebooks/${lab.lab_id}`}
          aria-label={`Open notebook for ${lab.title}`}
          title="Open notebook"
          className="flex size-10 shrink-0 items-center justify-center rounded-pill bg-side text-ink no-underline group-hover:bg-ink group-hover:text-bg"
        >
          <Icon name="forward" size={16} />
        </Link>
      </div>
    </li>
  );
}

interface LabGalleryProps {
  title: string;
  labs: readonly AssignedLab[];
  numbered?: boolean;
}

function LabGallery({ title, labs, numbered = false }: LabGalleryProps) {
  const done = labs.filter((lab) => lab.status !== 'not_started').length;
  return (
    <section aria-label={title} className="flex flex-col gap-5">
      <div className="flex items-center justify-between gap-4">
        <h2 className="text-lg font-medium tracking-tight text-ink">{title}</h2>
        {numbered ? (
          <span className="flex items-center gap-2 text-sm text-muted">
            <Ring part={done / labs.length} />
            {`${String(done)} of ${String(labs.length)} handed in`}
          </span>
        ) : null}
      </div>
      <ul aria-label={title} className="grid gap-x-6 gap-y-9 sm:grid-cols-2 xl:grid-cols-3">
        {labs.map((lab) => (
          <LabCard key={lab.assignment_id} lab={lab} number={numbered ? courseNumber(lab.slug) : null} />
        ))}
      </ul>
    </section>
  );
}

function LabPath({ labs }: { labs: readonly AssignedLab[] }) {
  const [now] = useState(() => Date.now());
  const core = labs.filter((lab) => courseNumber(lab.slug) !== null);
  const course = core.length < COURSE_FROM ? [] : core;
  const others = labs.filter((lab) => !course.includes(lab));
  const waiting = labs.filter((lab) => lab.status === 'not_started');
  const first = waiting.find((lab) => Date.parse(lab.due_at) > now) ?? waiting[0];
  const open = others.filter((lab) => lab.status === 'not_started' && lab !== first);
  const handedIn = others.filter((lab) => lab.status !== 'not_started');
  const groups = subjects.map(({ value, label }) => ({
    label,
    labs: open.filter((lab) => topicOf(lab.slug)?.subject === value),
  }));
  const unplaced = open.filter((lab) => topicOf(lab.slug) === undefined);
  return (
    <div className="flex flex-col gap-14">
      {first === undefined ? null : <UpNext lab={first} />}
      {course.length === 0 ? null : <LabGallery title="Core course" labs={course} numbered />}
      {unplaced.length === 0 ? null : <LabGallery title="More open labs" labs={unplaced} />}
      {groups.map((group) =>
        group.labs.length === 0 ? null : <LabGallery key={group.label} title={group.label} labs={group.labs} />,
      )}
      {handedIn.length === 0 ? null : <LabGallery title="Handed in" labs={handedIn} />}
    </div>
  );
}

const COURSE_FROM = 4;
const SEARCH_FROM = 7;

function matches(lab: AssignedLab, wanted: string, subject: Subject | 'all') {
  const known = topicOf(lab.slug);
  const words = `${lab.slug} ${lab.title} ${known?.topic ?? ''}`.toLowerCase();
  return words.includes(wanted) && (subject === 'all' || known?.subject === subject);
}

export default function LabListPage() {
  const labs = useQuery(assignedLabsQuery);
  const [search, setSearch] = useState('');
  const [subject, setSubject] = useState<Subject | 'all'>('all');
  const wanted = search.trim().toLowerCase();
  const present = subjects.filter(({ value }) => labs.data?.some((lab) => topicOf(lab.slug)?.subject === value));
  return (
    <>
      <div className="flex flex-wrap items-center justify-between gap-4">
        <PageHead title="My labs" />
        {(labs.data?.length ?? 0) < SEARCH_FROM ? null : (
          <label className="flex h-11 w-full items-center gap-3 rounded-pill bg-side px-4 text-muted focus-within:bg-bg focus-within:shadow-cell-active sm:w-72">
            <Icon name="search" size={16} />
            <span className="sr-only">Search your labs</span>
            <input
              type="search"
              value={search}
              placeholder="Search"
              onChange={(event) => {
                setSearch(event.target.value);
              }}
              className="w-full border-0 bg-transparent text-base text-ink focus-visible:shadow-none"
            />
          </label>
        )}
      </div>
      {present.length < 2 || (labs.data?.length ?? 0) < SEARCH_FROM ? null : (
        <div className="-mx-1 overflow-x-auto px-1 whitespace-nowrap">
          <div className="w-max">
            <Segmented
              label="Subject"
              options={[{ value: 'all', label: 'All' }, ...present]}
              value={subject}
              onChange={setSubject}
            />
          </div>
        </div>
      )}
      <QueryStatus query={labs} loading="Loading your labs" failure="Your labs could not be loaded">
        {(list) => {
          const ordered = [...list].sort(courseOrder);
          if (wanted !== '' || subject !== 'all') {
            const found = ordered.filter((lab) => matches(lab, wanted, subject));
            return found.length === 0 ? (
              <EmptyState
                title="No lab matches"
                detail="Try one word from the title, or choose another subject."
                action={
                  <Button
                    onClick={() => {
                      setSearch('');
                      setSubject('all');
                    }}
                  >
                    Show all labs
                  </Button>
                }
              />
            ) : (
              <LabGallery title={found.length === 1 ? '1 lab' : `${String(found.length)} labs`} labs={found} />
            );
          }
          return list.length === 0 ? (
            <EmptyState
              title="No labs are open yet"
              detail="A lab appears here when your faculty publish it to your batch and its opening time has passed. If your faculty told you a lab is ready, check that you are signed in with your REVA account, or ask them."
              action={<ButtonLink to="/">Back to home</ButtonLink>}
            />
          ) : (
            <LabPath labs={ordered} />
          );
        }}
      </QueryStatus>
    </>
  );
}
