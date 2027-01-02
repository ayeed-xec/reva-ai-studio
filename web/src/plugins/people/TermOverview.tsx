import { useState } from 'react';
import { Link } from 'react-router';
import { Icon } from '../../ui/Icon';
import { Pill } from '../../ui/Pill';
import type { CohortSummary } from './api';
import { byNextDue, nextDue, shortDay } from './batchDates';
import { programmeAndYear, roleLabel } from './describe';
import { LabRows } from './LabRows';
import { useLabsOfBatches, type BatchLab } from './labsOfBatches';

const NAMES_SHOWN = 3;
const LABS_SHOWN = 3;

function hasTeacher(cohort: CohortSummary) {
  return cohort.faculty.some((member) => member.role === 'teacher');
}

function teachersOf(cohort: CohortSummary) {
  const names = cohort.faculty.map((member) =>
    member.role === 'teacher' ? member.display_name : `${member.display_name} (${roleLabel(member)})`,
  );
  const more = names.length - NAMES_SHOWN;
  return more > 0 ? `${names.slice(0, NAMES_SHOWN).join(', ')} and ${String(more)} more` : names.join(', ');
}

function withoutLeadText(labs: readonly BatchLab[]) {
  const count = labs.filter((lab) => !lab.hasLead).length;
  if (count === 0) {
    return null;
  }
  return count === 1 ? '1 lab has no lead' : `${String(count)} labs have no lead`;
}

function Fact({ name, value }: { name: string; value: string }) {
  return (
    <div className="flex flex-col-reverse gap-0.5">
      <dt className="text-sm text-muted">{name}</dt>
      <dd className="text-md font-medium tracking-tight whitespace-nowrap text-ink tabular-nums">{value}</dd>
    </div>
  );
}

interface BatchCardProps {
  cohort: CohortSummary;
  to: string;
  labs: readonly BatchLab[] | null;
  waitingLabs: string;
  withLabs: boolean;
  now: number;
}

function BatchCard({ cohort, to, labs, waitingLabs, withLabs, now }: BatchCardProps) {
  const teachers = teachersOf(cohort);
  const noLead = withoutLeadText(labs ?? []);
  return (
    <li className="group relative flex flex-col gap-6 rounded-lg bg-bg p-6 shadow-cell hover:shadow-cell-active motion-safe:transition-shadow">
      <div className="grid items-center gap-x-8 gap-y-5 md:grid-cols-[minmax(0,1fr)_18rem_1rem]">
        <div className="flex min-w-0 flex-col gap-1">
          <h2 className="text-md font-medium tracking-tight">
            <Link to={to} className="text-ink no-underline after:absolute after:inset-0 after:rounded-lg group-hover:text-action">
              {cohort.name}
            </Link>
          </h2>
          <p className="text-sm text-muted">{programmeAndYear(cohort)}</p>
          {teachers === '' ? null : <p className="text-sm text-text">{teachers}</p>}
          {hasTeacher(cohort) && noLead === null ? null : (
            <p className="mt-1 flex flex-wrap gap-1.5">
              {hasTeacher(cohort) ? null : <Pill tone="warn">No teacher</Pill>}
              {noLead === null ? null : <Pill tone="warn">{noLead}</Pill>}
            </p>
          )}
        </div>
        <dl className="grid grid-cols-[1fr_1fr_1.4fr] gap-4">
          <Fact name="Students" value={String(cohort.enrolled)} />
          <Fact name="Labs" value={labs === null ? waitingLabs : String(labs.length)} />
          <Fact name="Next due" value={labs === null ? waitingLabs : nextDue(labs, now)} />
        </dl>
        <span className="text-muted group-hover:text-ink max-md:hidden">
          <Icon name="forward" size={16} />
        </span>
      </div>
      {!withLabs || labs === null || labs.length === 0 ? null : (
        <LabRows
          label={`Labs of ${cohort.name}`}
          labs={byNextDue(labs, now).slice(0, LABS_SHOWN)}
          lines={(lab) => [`Due ${shortDay.format(new Date(lab.dueAt))}`]}
        />
      )}
    </li>
  );
}

interface TermOverviewProps {
  caption: string;
  cohorts: readonly CohortSummary[];
  linkTo: (cohort: CohortSummary) => string;
  withLabs?: boolean;
}

export function TermOverview({ caption, cohorts, linkTo, withLabs = false }: TermOverviewProps) {
  const { byBatch, available, loading } = useLabsOfBatches();
  const [now] = useState(() => Date.now());
  const [unstaffed, setUnstaffed] = useState(false);
  const withoutTeacher = cohorts.filter((cohort) => !hasTeacher(cohort));
  const shown = unstaffed ? withoutTeacher : cohorts;
  return (
    <div className="flex flex-col gap-4">
      {withoutTeacher.length === 0 ? null : (
        <label className="flex items-center gap-2 text-sm text-text">
          <input
            type="checkbox"
            checked={unstaffed}
            onChange={(event) => {
              setUnstaffed(event.target.checked);
            }}
          />
          {`Show only batches with no teacher (${String(withoutTeacher.length)})`}
        </label>
      )}
      <ul aria-label={caption} className="flex flex-col gap-4">
        {shown.map((cohort) => (
          <BatchCard
            key={cohort.id}
            cohort={cohort}
            to={linkTo(cohort)}
            labs={available && !loading ? (byBatch.get(cohort.id) ?? []) : null}
            waitingLabs={loading ? 'Loading' : 'Not shown'}
            withLabs={withLabs}
            now={now}
          />
        ))}
      </ul>
    </div>
  );
}
