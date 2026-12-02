import { useState } from 'react';
import { Link } from 'react-router';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import type { CohortSummary } from './api';
import { roleLabel } from './describe';
import { useLabsOfBatches, type BatchLab } from './labsOfBatches';

const day = new Intl.DateTimeFormat('en-IN', { weekday: 'short', day: 'numeric', month: 'short' });

function hasTeacher(cohort: CohortSummary) {
  return cohort.faculty.some((member) => member.role === 'teacher');
}

function nextDue(labs: readonly BatchLab[]) {
  const now = Date.now();
  const coming = labs.map((lab) => new Date(lab.dueAt)).filter((due) => due.getTime() >= now);
  const first = coming.sort((a, b) => a.getTime() - b.getTime())[0];
  return first === undefined ? '—' : day.format(first);
}

interface TermOverviewProps {
  caption: string;
  cohorts: readonly CohortSummary[];
  linkTo: (cohort: CohortSummary) => string;
}

export function TermOverview({ caption, cohorts, linkTo }: TermOverviewProps) {
  const { byBatch, available, loading } = useLabsOfBatches();
  const [unstaffed, setUnstaffed] = useState(false);
  const withoutTeacher = cohorts.filter((cohort) => !hasTeacher(cohort));
  const shown = unstaffed ? withoutTeacher : cohorts;
  const labsOf = (cohort: CohortSummary) => byBatch.get(cohort.id) ?? [];
  return (
    <div className="flex flex-col gap-3">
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
      <Table
        caption={caption}
        rows={shown}
        rowKey={(cohort) => cohort.id}
        columns={[
          {
            header: 'Batch',
            cell: (cohort) => (
              <Link to={linkTo(cohort)} className="font-medium text-action hover:text-action-hover">
                {cohort.name}
              </Link>
            ),
          },
          { header: 'Students', cell: (cohort) => cohort.enrolled, numeric: true },
          {
            header: 'Teachers',
            cell: (cohort) => (
              <span className="flex flex-wrap items-center gap-2">
                {cohort.faculty.map((member) => (
                  <span key={member.id}>{`${member.display_name}${member.role === 'teacher' ? '' : ` (${roleLabel(member)})`}`}</span>
                ))}
                {hasTeacher(cohort) ? null : <Pill tone="warn">No teacher</Pill>}
              </span>
            ),
          },
          {
            header: 'Labs',
            cell: (cohort) => {
              if (!available) {
                return loading ? 'Loading' : '—';
              }
              const labs = labsOf(cohort);
              return labs.length === 0 ? (
                <Pill tone="info">No labs yet</Pill>
              ) : (
                <span className="flex flex-wrap items-center gap-2">
                  {labs.map((lab) => lab.title).join(', ')}
                  {labs.some((lab) => !lab.hasLead) ? <Pill tone="warn">Lab has no lead</Pill> : null}
                </span>
              );
            },
          },
          { header: 'Next due', cell: (cohort) => nextDue(labsOf(cohort)) },
        ]}
      />
    </div>
  );
}
