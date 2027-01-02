import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { NoBatchState, useHasNoBatch } from '../../shell/NoBatch';
import { topicOf } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { formatDate } from '../../ui/formatDate';
import { LabCover } from '../../ui/LabCover';
import { PageHead } from '../../ui/PageHead';
import { Ring } from '../../ui/Ring';
import { EmptyState } from '../../ui/states';
import {
  batchGradesCsvUrl,
  classNamesQuery,
  gradingAssignmentsQuery,
  labSlugsQuery,
  type GradingAssignment,
} from './api';
import { submittedText } from './display';
import { SearchField } from './SearchField';

const QUIET_SHOWN = 12;
const SEARCH_FROM = 7;

interface Listed {
  assignment: GradingAssignment;
  topic: string | undefined;
  batch: string | undefined;
}

function placeOf({ batch, assignment }: Listed) {
  const due = formatDate(assignment.due_at);
  return batch === undefined ? `Due ${due}` : `${batch}, due ${due}`;
}

function WorkRow({ listed, first }: { listed: Listed; first: boolean }) {
  const { assignment, topic } = listed;
  return (
    <li className="grid grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-x-5 gap-y-3 rounded-lg p-3 hover:bg-side md:grid-cols-[7rem_minmax(0,1fr)_15rem_6.5rem]">
      <div className="aspect-[3/2] overflow-hidden rounded-box">
        <LabCover lab={assignment.lab_id} title={assignment.title} />
      </div>
      <div className="flex min-w-0 flex-col gap-0.5">
        <h3 className="text-md font-medium tracking-tight text-ink">{assignment.title}</h3>
        {topic === undefined ? null : <p className="text-sm text-text">{topic}</p>}
        <p className="text-sm text-muted">{placeOf(listed)}</p>
      </div>
      <div className="flex items-center gap-3 max-md:col-start-2">
        <Ring part={assignment.enrolled === 0 ? 0 : assignment.students / assignment.enrolled} size={28} />
        <div className="flex flex-col text-sm">
          <span className="font-medium text-ink">{`${submittedText(assignment.students, assignment.enrolled)} submitted`}</span>
          {assignment.waiting === 0 ? null : (
            <span className="text-text">{`${String(assignment.waiting)} waiting to be graded`}</span>
          )}
          <span className="text-muted">
            {assignment.released_at === null ? 'Grades hidden from students' : 'Grades released'}
          </span>
        </div>
      </div>
      <div className="grid max-md:col-start-2 max-md:w-26">
        <ButtonLink
          variant={first ? 'primary' : 'secondary'}
          to={`/grading/review/${assignment.assignment_id}`}
        >
          Review <span className="sr-only">{assignment.title}</span>
        </ButtonLink>
      </div>
    </li>
  );
}

function WorkList({ title, list, lead = false }: { title: string; list: readonly Listed[]; lead?: boolean }) {
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <h2 className="text-lg font-medium tracking-tight text-ink">{title}</h2>
      <ul aria-label={title} className="-mx-3 flex flex-col gap-1">
        {list.map((listed, place) => (
          <WorkRow key={listed.assignment.assignment_id} listed={listed} first={lead && place === 0} />
        ))}
      </ul>
    </section>
  );
}

function QuietList({ list }: { list: readonly Listed[] }) {
  const [all, setAll] = useState(false);
  const shown = all ? list : list.slice(0, QUIET_SHOWN);
  const title = 'No submissions yet';
  return (
    <section aria-label={title} className="flex flex-col gap-3">
      <h2 className="flex items-baseline gap-2 text-lg font-medium tracking-tight text-ink">
        {title}
        <span className="text-sm font-normal text-muted tabular-nums">{list.length}</span>
      </h2>
      <ul aria-label={title} className="-mx-3 grid gap-x-6 gap-y-1 md:grid-cols-2">
        {shown.map((listed) => (
          <li key={listed.assignment.assignment_id}>
            <Link
              to={`/grading/review/${listed.assignment.assignment_id}`}
              className="flex items-center gap-4 rounded-lg p-3 text-ink no-underline hover:bg-side"
            >
              <span className="aspect-[3/2] w-16 shrink-0 overflow-hidden rounded-box">
                <LabCover lab={listed.assignment.lab_id} title={listed.assignment.title} />
              </span>
              <span className="flex min-w-0 flex-col gap-0.5">
                <span className="font-medium">{listed.assignment.title}</span>
                {listed.topic === undefined ? null : <span className="text-sm text-text">{listed.topic}</span>}
                <span className="text-sm text-muted">{placeOf(listed)}</span>
              </span>
            </Link>
          </li>
        ))}
      </ul>
      {shown.length === list.length ? null : (
        <div>
          <Button
            onClick={() => {
              setAll(true);
            }}
          >
            {`Show all ${String(list.length)}`}
          </Button>
        </div>
      )}
    </section>
  );
}

function BatchMarks({ list }: { list: readonly Listed[] }) {
  const batches = new Map(list.map(({ assignment, batch }) => [assignment.batch_id, batch ?? 'Your batch']));
  return (
    <section aria-labelledby="batch-marks" className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <h2 id="batch-marks" className="text-lg font-medium tracking-tight text-ink">
          Marks for the whole batch
        </h2>
        <p className="text-sm text-muted">
          Every student, every lab and the total, for Excel. It includes marks you have not released yet.
        </p>
      </div>
      <ul className="flex flex-col divide-y divide-line rounded-lg bg-bg px-5 shadow-cell">
        {[...batches].map(([id, name]) => (
          <li key={id} className="flex flex-wrap items-center justify-between gap-3 py-3">
            <span className="font-medium text-ink">{name}</span>
            <ButtonLink to={batchGradesCsvUrl(id)} reloadDocument download aria-label={`Download the marks of ${name}`}>
              Download marks
            </ButtonLink>
          </li>
        ))}
      </ul>
    </section>
  );
}

function byNeed(one: Listed, other: Listed) {
  return (
    other.assignment.waiting - one.assignment.waiting ||
    Date.parse(one.assignment.due_at) - Date.parse(other.assignment.due_at)
  );
}

function Groups({ list, searching }: { list: readonly Listed[]; searching: boolean }) {
  const handedIn = list.filter(({ assignment }) => assignment.students > 0);
  const open = handedIn.filter(({ assignment }) => assignment.released_at === null || assignment.waiting > 0).sort(byNeed);
  const released = handedIn.filter((listed) => !open.includes(listed));
  const quiet = list.filter(({ assignment }) => assignment.students === 0);
  if (list.length === 0) {
    return <EmptyState title="No lab matches" detail="Try one word from the lab, its topic or the batch." />;
  }
  return (
    <div className="flex flex-col gap-12">
      {open.length > 0 ? (
        <WorkList title="To review" list={open} lead />
      ) : searching ? null : (
        <p className="text-base text-muted">No work is waiting for your review.</p>
      )}
      {quiet.length === 0 ? null : <QuietList list={quiet} />}
      {released.length === 0 ? null : <WorkList title="Grades released" list={released} />}
      {searching ? null : <BatchMarks list={list} />}
    </div>
  );
}

export default function ReviewPage() {
  const assignments = useQuery(gradingAssignmentsQuery);
  const rights = useRights();
  const classes = useQuery({ ...classNamesQuery(rights.everywhere('people.manage_cohorts')), enabled: rights.loaded });
  const slugs = useQuery(labSlugsQuery);
  const noBatch = useHasNoBatch();
  const [search, setSearch] = useState('');
  const wanted = search.trim().toLowerCase();

  function listedOf(assignment: GradingAssignment): Listed {
    return {
      assignment,
      topic: topicOf(slugs.data?.get(assignment.lab_id) ?? '')?.topic,
      batch: classes.data?.get(assignment.batch_id),
    };
  }

  return (
    <>
      <PageHead
        title="Grading"
        subtitle="The grader scores each submission. Review the scores, then release them to students."
        actions={
          (assignments.data?.length ?? 0) < SEARCH_FROM ? undefined : (
            <div className="w-full sm:w-72">
              <SearchField label="Search labs to grade" value={search} onChange={setSearch} />
            </div>
          )
        }
      />
      <QueryStatus query={assignments} loading="Loading the assignments" failure="The assignments could not be loaded">
        {(list) =>
          list.length === 0 && noBatch ? (
            <NoBatchState />
          ) : list.length === 0 ? (
            <EmptyState
              title="Nothing to grade yet"
              detail="Publish a lab to a class first. Grading starts automatically once students submit."
              action={<ButtonLink to="/teaching/labs" variant="primary">Build and publish labs</ButtonLink>}
            />
          ) : (
            <Groups
              searching={wanted !== ''}
              list={list
                .map(listedOf)
                .filter(({ assignment, topic, batch }) =>
                  `${assignment.title} ${topic ?? ''} ${batch ?? ''}`.toLowerCase().includes(wanted),
                )}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
