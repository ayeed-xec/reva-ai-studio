import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { topicOf } from '../../shell/programme';
import { NoBatchState, useHasNoBatch } from '../../shell/NoBatch';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { myLabsQuery, type LabSummary } from './api';
import { ClassSessions } from './ClassSlotsPanel';
import { LabFilter, SearchInput } from './LabFilter';
import { byCourse, deviceOf, matchesLab, searchFrom, type SubjectChoice } from './labFilters';
import { LabRow, LabRows } from './LabRow';
import { teamSummary } from './labels';
import { NewLabDialog } from './NewLabForm';

const batchesShown = 2;

function Submissions({ batches }: { batches: LabSummary['batches'] }) {
  if (batches.length === 0) {
    return <p className="text-muted">No batch yet</p>;
  }
  const more = batches.length - batchesShown;
  return (
    <ul className="flex flex-col gap-0.5">
      {batches.slice(0, batchesShown).map((batch) => (
        <li key={batch.id} className="text-text">
          {`${batch.name}: ${String(batch.submitted)} of ${String(batch.enrolled)} submitted`}
        </li>
      ))}
      {more > 0 ? <li className="text-muted">{`and ${String(more)} more`}</li> : null}
    </ul>
  );
}

function MyLab({ lab }: { lab: LabSummary }) {
  const lead = teamSummary(lab.team);
  const device = deviceOf(lab.slug);
  return (
    <LabRow
      cover={lab.id}
      title={lab.title}
      to={`/teaching/labs/${lab.id}`}
      topic={topicOf(lab.slug)?.topic}
      facts={[
        lab.slug,
        ...(device === null ? [] : [device]),
        lead ?? <Pill key="lead" tone="warn">No lead</Pill>,
      ]}
    >
      <div className="flex flex-wrap items-center gap-x-6 gap-y-1 text-sm lg:w-104 lg:flex-nowrap lg:justify-between">
        <Submissions batches={lab.batches} />
        {lab.latest_published ? (
          <span className="whitespace-nowrap text-muted">{`Version ${String(lab.latest_version)} published`}</span>
        ) : (
          <Pill tone="info">{`Version ${String(lab.latest_version)} draft`}</Pill>
        )}
      </div>
    </LabRow>
  );
}

function LabChooser({ labs }: { labs: readonly LabSummary[] }) {
  const [leadless, setLeadless] = useState(false);
  const [search, setSearch] = useState('');
  const [subject, setSubject] = useState<SubjectChoice>('all');
  const withoutLead = labs.filter((lab) => teamSummary(lab.team) === null);
  const shown = [...(leadless ? withoutLead : labs)]
    .filter((lab) => matchesLab(lab.slug, lab.title, search, subject))
    .sort((one, other) => byCourse(one.slug, other.slug));
  return (
    <section aria-label="Labs" className="flex flex-col gap-4">
      {labs.length < searchFrom ? null : (
        <LabFilter
          codes={labs.map((lab) => lab.slug)}
          subject={subject}
          onSubject={setSubject}
          search={<SearchInput label="Search your labs" value={search} onChange={setSearch} />}
        />
      )}
      {withoutLead.length === 0 ? null : (
        <label className="flex items-center gap-2 text-sm text-text">
          <input
            type="checkbox"
            checked={leadless}
            onChange={(event) => {
              setLeadless(event.target.checked);
            }}
          />
          {`Show only labs with no lead (${String(withoutLead.length)})`}
        </label>
      )}
      {shown.length === 0 ? (
        <EmptyState
          title="No lab matches"
          detail="Try one word from the title, or choose another subject."
          action={
            <Button
              onClick={() => {
                setSearch('');
                setSubject('all');
                setLeadless(false);
              }}
            >
              Show all labs
            </Button>
          }
        />
      ) : (
        <LabRows label="Your labs">
          {shown.map((lab) => (
            <MyLab key={lab.id} lab={lab} />
          ))}
        </LabRows>
      )}
    </section>
  );
}

export default function LabBuilderPage() {
  const noBatch = useHasNoBatch();
  const labs = useQuery(myLabsQuery);
  const [creating, setCreating] = useState(false);
  return (
    <>
      <PageHead
        title="Build labs"
        actions={
          <Button
            variant="primary"
            onClick={() => {
              setCreating(true);
            }}
          >
            Create a lab
          </Button>
        }
      />
      {noBatch ? <NoBatchState /> : null}
      <ClassSessions />
      <QueryStatus query={labs} loading="Loading your labs" failure="Your labs could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No labs yet"
              detail="Copy a ready-made lab from the library, or create your own."
              action={<ButtonLink to="/teaching/library">Open the lab library</ButtonLink>}
            />
          ) : (
            <LabChooser labs={list} />
          )
        }
      </QueryStatus>
      {creating ? (
        <NewLabDialog
          onClose={() => {
            setCreating(false);
          }}
        />
      ) : null}
    </>
  );
}
