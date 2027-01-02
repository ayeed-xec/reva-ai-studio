import { useQuery } from '@tanstack/react-query';
import { useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { LabCover } from '../../ui/LabCover';
import { PageHead } from '../../ui/PageHead';
import { Ring } from '../../ui/Ring';
import { EmptyState } from '../../ui/states';
import { myAssignmentsQuery, openLabsQuery, type MyAssignment, type OpenLab } from './api';
import { LateBadge, StatePill, scoreText, when } from './display';

function Status({ assignment }: { assignment: MyAssignment }) {
  const { latest } = assignment;
  if (latest === null) {
    return <span className="text-muted">Not submitted</span>;
  }
  if (latest.state === 'graded' && assignment.released_at === null) {
    return <span className="text-muted">Submitted, waiting for grades to be released</span>;
  }
  return <StatePill state={latest.state} />;
}

interface RowProps {
  lab: string;
  title: string;
  detail: string;
  late?: boolean;
  status: ReactNode;
  score?: string | undefined;
  action?: ReactNode;
}

function Row({ lab, title, detail, late = false, status, score, action }: RowProps) {
  return (
    <li className="grid grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-x-5 gap-y-3 rounded-lg p-3 hover:bg-side md:grid-cols-[7rem_minmax(0,1fr)_13rem_6rem_10.5rem]">
      <div className="aspect-[3/2] overflow-hidden rounded-box">
        <LabCover lab={lab} title={title} />
      </div>
      <div className="flex min-w-0 flex-col gap-0.5">
        <h3 className="flex flex-wrap items-center gap-2 text-md font-medium tracking-tight text-ink">
          {title}
          <LateBadge late={late} />
        </h3>
        <p className="text-sm text-muted">{detail}</p>
      </div>
      <div className="text-sm max-md:col-start-2">{status}</div>
      <p className="text-lg font-medium tracking-tight whitespace-nowrap text-ink tabular-nums max-md:col-start-2 max-md:empty:hidden md:text-right">
        {score}
      </p>
      <div className="flex items-center gap-2 max-md:col-start-2 md:justify-end">
        {action === undefined ? null : <span className="grid w-24">{action}</span>}
        <Link
          to={`/notebooks/${lab}`}
          title="Open notebook"
          className="flex size-10 shrink-0 items-center justify-center rounded-pill text-ink hover:bg-hover"
        >
          <Icon name="notebook" />
          <span className="sr-only">Open notebook for {title}</span>
        </Link>
      </div>
    </li>
  );
}

function Rows({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <h2 className="text-lg font-medium tracking-tight text-ink">{title}</h2>
      <ul aria-label={title} className="-mx-3 flex flex-col gap-1">
        {children}
      </ul>
    </section>
  );
}

function Result({ list }: { list: readonly MyAssignment[] }) {
  const scores = list.flatMap((assignment) => {
    const score = assignment.latest?.score ?? null;
    return assignment.released_at === null || score === null ? [] : [score];
  });
  const points = scores.reduce((total, score) => total + score.points, 0);
  const possible = scores.reduce((total, score) => total + score.points_possible, 0);
  const submitted = list.filter((assignment) => assignment.latest !== null).length;
  return (
    <section aria-label="My result so far" className="flex flex-wrap items-center gap-x-10 gap-y-5 rounded-panel bg-side p-7">
      <div className="flex items-center gap-5">
        <Ring part={possible === 0 ? 0 : points / possible} size={64} />
        <div className="flex flex-col gap-0.5">
          <p className="text-lg font-medium tracking-tight text-ink tabular-nums">
            {scores.length === 0 ? 'No scores yet' : `${String(points)} of ${String(possible)} points`}
          </p>
          <p className="text-sm text-muted">
            {scores.length === 0
              ? 'Scores appear when your faculty releases them.'
              : `From ${scores.length === 1 ? '1 lab' : `${String(scores.length)} labs`} with a released score`}
          </p>
        </div>
      </div>
      <p className="text-base text-muted">
        <span className="font-medium text-ink tabular-nums">{`${String(submitted)} of ${String(list.length)}`}</span> labs submitted
      </p>
    </section>
  );
}

function GradedAssignments({ list }: { list: readonly MyAssignment[] }) {
  const next = [...list]
    .filter((assignment) => assignment.latest === null)
    .sort((one, other) => Date.parse(one.due_at) - Date.parse(other.due_at))[0];
  return (
    <Rows title="Graded assignments">
      {list.map((assignment) => (
        <Row
          key={assignment.assignment_id}
          lab={assignment.lab_id}
          title={assignment.title}
          detail={`Due ${when(assignment.extension?.due_at ?? assignment.due_at)}`}
          late={assignment.latest?.late ?? false}
          status={<Status assignment={assignment} />}
          score={
            assignment.released_at === null || (assignment.latest?.score ?? null) === null
              ? undefined
              : scoreText(assignment.latest?.score ?? null)
          }
          action={
            <ButtonLink
              variant={assignment === next ? 'primary' : 'secondary'}
              to={`/grading/assignments/${assignment.assignment_id}`}
            >
              {assignment.latest === null ? 'Submit ' : 'Open '}
              <span className="sr-only">{assignment.title}</span>
            </ButtonLink>
          }
        />
      ))}
    </Rows>
  );
}

const LABS_SHOWN = 4;

function UngradedLabs({ labs }: { labs: readonly OpenLab[] }) {
  const [all, setAll] = useState(false);
  return (
    <div className="flex flex-col gap-4">
      <Rows title="Other open labs">
        {(all ? labs : labs.slice(0, LABS_SHOWN)).map((lab) => (
          <Row
            key={lab.assignment_id}
            lab={lab.lab_id}
            title={lab.title}
            detail={`Due ${when(lab.due_at)} · ${lab.batch_name}`}
            status={<span className="text-muted">Not graded online</span>}
          />
        ))}
      </Rows>
      {labs.length <= LABS_SHOWN ? null : (
        <div>
          <Button
            aria-expanded={all}
            onClick={() => {
              setAll(!all);
            }}
          >
            {all ? 'Show fewer' : `Show all ${String(labs.length)} labs`}
          </Button>
        </div>
      )}
    </div>
  );
}

export default function GradesPage() {
  const assignments = useQuery(myAssignmentsQuery);
  const open = useQuery(openLabsQuery);
  return (
    <>
      <PageHead
        title="My grades"
        subtitle="Submit your notebook for each lab here. Your score appears once your instructor releases the grades."
      />
      <QueryStatus query={assignments} loading="Loading your assignments" failure="Your assignments could not be loaded">
        {(list) => {
          const graded = new Set(list.map((assignment) => assignment.assignment_id));
          const ungraded = (open.data ?? []).filter((lab) => !graded.has(lab.assignment_id));
          if (list.length === 0 && ungraded.length === 0) {
            return (
              <EmptyState
                title="Nothing to submit yet"
                detail="Labs appear here after your faculty publishes one to your batch. If you expected one, ask your faculty member."
                action={
                  <ButtonLink to="/labs" variant="primary">
                    Go to my labs
                  </ButtonLink>
                }
              />
            );
          }
          return (
            <div className="flex flex-col gap-12">
              {list.length === 0 ? null : <Result list={list} />}
              {list.length === 0 ? null : <GradedAssignments list={list} />}
              {ungraded.length === 0 ? null : <UngradedLabs labs={ungraded} />}
            </div>
          );
        }}
      </QueryStatus>
    </>
  );
}
