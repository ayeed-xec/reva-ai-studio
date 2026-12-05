import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Link, useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextInput, type SelectOption } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import {
  libraryFilterNames,
  libraryQuery,
  noLibraryFilters,
  type LibraryFacets,
  type LibraryFilterName,
  type LibraryFilters,
  type LibraryLabSummary,
} from './libraryApi';
import { libraryLabPath, trackLabels, yearLabel } from './libraryLabels';

function filtersOf(search: URLSearchParams): LibraryFilters {
  return {
    course: search.get('course') ?? '',
    year: search.get('year') ?? '',
    track: search.get('track') ?? '',
    domain: search.get('domain') ?? '',
    level: search.get('level') ?? '',
    q: search.get('q') ?? '',
  };
}

function searchOf(filters: LibraryFilters): URLSearchParams {
  return new URLSearchParams(
    libraryFilterNames.filter((name) => filters[name].trim() !== '').map((name) => [name, filters[name].trim()]),
  );
}

function isFiltered(filters: LibraryFilters) {
  return libraryFilterNames.some((name) => filters[name].trim() !== '');
}

interface Choice {
  name: Exclude<LibraryFilterName, 'q'>;
  label: string;
  any: string;
  options: readonly SelectOption[];
}

function choicesOf(facets: LibraryFacets): Choice[] {
  return [
    { name: 'course', label: 'Course', any: 'Any course', options: facets.courses.map((course) => ({ value: course, label: course })) },
    {
      name: 'year',
      label: 'Year',
      any: 'Any year',
      options: facets.years.map((year) => ({ value: String(year), label: yearLabel(year) })),
    },
    {
      name: 'track',
      label: 'Track',
      any: 'Any track',
      options: facets.tracks.map((track) => ({ value: track, label: trackLabels[track] })),
    },
    { name: 'domain', label: 'Domain', any: 'Any domain', options: facets.domains.map((domain) => ({ value: domain, label: domain })) },
    { name: 'level', label: 'Level', any: 'Any level', options: facets.levels.map((level) => ({ value: level, label: level })) },
  ];
}

function withCurrent(options: readonly SelectOption[], current: string) {
  return current === '' || options.some((option) => option.value === current)
    ? options
    : [...options, { value: current, label: current }];
}

interface FilterProps {
  facets: LibraryFacets;
  filters: LibraryFilters;
  onChange: (filters: LibraryFilters) => void;
}

function SearchBox({ filters, onChange }: Omit<FilterProps, 'facets'>) {
  const [text, setText] = useState(filters.q);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onChange({ ...filters, q: text });
  }

  return (
    <form role="search" aria-label="Search the lab library" onSubmit={submit} className="flex items-end gap-2">
      <div className="min-w-0 flex-1">
        <Field label="Search" hint="Words from the title, objective or lab id, e.g. sentiment.">
          {(control) => (
            <TextInput
              {...control}
              type="search"
              value={text}
              onChange={(event) => {
                setText(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      <div className="pb-5">
        <Button type="submit">Search</Button>
      </div>
    </form>
  );
}

const moreFilterNames: readonly Choice['name'][] = ['year', 'track', 'domain'];

function ChoiceField({ choice, filters, onChange }: { choice: Choice } & Omit<FilterProps, 'facets'>) {
  return (
    <Field label={choice.label}>
      {(control) => (
        <Select
          {...control}
          value={filters[choice.name]}
          options={[{ value: '', label: choice.any }, ...withCurrent(choice.options, filters[choice.name])]}
          onChange={(event) => {
            onChange({ ...filters, [choice.name]: event.target.value });
          }}
        />
      )}
    </Field>
  );
}

function Filters({ facets, filters, onChange }: FilterProps) {
  const choices = choicesOf(facets);
  const main = choices.filter((choice) => !moreFilterNames.includes(choice.name));
  const more = choices.filter((choice) => moreFilterNames.includes(choice.name));
  const moreInUse = more.filter((choice) => filters[choice.name] !== '').length;
  return (
    <div className="flex flex-col gap-3">
      <div className="grid gap-3 sm:grid-cols-2">
        {main.map((choice) => (
          <ChoiceField key={choice.name} choice={choice} filters={filters} onChange={onChange} />
        ))}
      </div>
      <details open={moreInUse > 0} className="text-sm">
        <summary className="cursor-pointer font-medium text-action">
          {moreInUse > 0 ? `More filters (${String(moreInUse)} in use)` : 'More filters'}
        </summary>
        <div className="mt-3 grid gap-3 sm:grid-cols-3">
          {more.map((choice) => (
            <ChoiceField key={choice.name} choice={choice} filters={filters} onChange={onChange} />
          ))}
        </div>
      </details>
      <SearchBox key={filters.q} filters={filters} onChange={onChange} />
    </div>
  );
}

function StatusCell({ lab }: { lab: LibraryLabSummary }) {
  return (
    <span className="flex flex-wrap gap-1">
      {lab.status === 'planned' ? <Pill tone="warn">Planned</Pill> : <Pill tone="ok">Ready</Pill>}
      {lab.hidden ? <Pill tone="neutral">Hidden from faculty</Pill> : null}
    </span>
  );
}

function Results({ labs }: { labs: readonly LibraryLabSummary[] }) {
  const planned = labs.some((lab) => lab.status === 'planned');
  const hidden = labs.some((lab) => lab.hidden);
  return (
    <div className="flex flex-col gap-3">
      <Table
        caption="Labs in the library"
        rows={labs}
        rowKey={(lab) => lab.id}
        columns={[
          { header: 'Id', cell: (lab) => <span className="font-mono text-xs text-muted">{lab.id}</span> },
          {
            header: 'Lab',
            cell: (lab) => (
              <Link to={libraryLabPath(lab.id)} className="font-semibold text-action">
                {lab.title}
              </Link>
            ),
          },
          { header: 'Courses', cell: (lab) => lab.courses.join(', ') },
          { header: 'Year', cell: (lab) => yearLabel(lab.year) },
          { header: 'Track', cell: (lab) => trackLabels[lab.track] },
          { header: 'Domain', cell: (lab) => lab.domain },
          { header: 'Level', cell: (lab) => lab.level },
          { header: 'Time', cell: (lab) => lab.time },
          ...(planned || hidden ? [{ header: 'Status', cell: (lab: LibraryLabSummary) => <StatusCell lab={lab} /> }] : []),
        ]}
      />
      {planned ? (
        <p className="text-sm text-muted">
          Planned labs are still being written. You can read what they will cover, but you cannot use them until an
          administrator uploads the finished lab.
        </p>
      ) : null}
      {hidden ? (
        <p className="text-sm text-muted">
          Labs hidden from faculty are shown only to administrators. Show them again under Administration, Lab library.
        </p>
      ) : null}
    </div>
  );
}

function EmptyLibrary() {
  const rights = useRights();
  return (
    <EmptyState
      title="The lab library is empty"
      detail="An administrator adds labs by uploading lab bundles under Administration, Lab library. Until then, you can create your own lab under Teaching, Labs."
      action={
        rights.everywhere('labs.manage_library') ? (
          <ButtonLink variant="primary" to="/admin/library">
            Upload a bundle
          </ButtonLink>
        ) : (
          <ButtonLink to="/teaching/labs">Create your own lab</ButtonLink>
        )
      }
    />
  );
}

export default function LibraryPage() {
  const [search, setSearch] = useSearchParams();
  const filters = filtersOf(search);
  const library = useQuery(libraryQuery(filters));

  function apply(next: LibraryFilters) {
    setSearch(searchOf(next));
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Lab library"
        subtitle="Ready-made labs you can preview and copy into your own lab. Your copy is yours to edit and publish to a batch."
        actions={<ButtonLink to="/teaching/labs">Your labs</ButtonLink>}
      />
      <QueryStatus query={library} loading="Loading the lab library" failure="The lab library could not be loaded">
        {({ labs, facets }) => {
          if (labs.length === 0 && (!isFiltered(filters) || facets.years.length === 0)) {
            return <EmptyLibrary />;
          }
          return (
            <Panel title="Find a lab">
              <div className="flex flex-col gap-4">
                <Filters facets={facets} filters={filters} onChange={apply} />
                {labs.length === 0 ? (
                  <EmptyState
                    title="No lab matches these filters"
                    detail="Choose Any for a filter or search for fewer words to see more labs."
                    action={
                      <Button
                        variant="primary"
                        onClick={() => {
                          apply(noLibraryFilters);
                        }}
                      >
                        Clear filters
                      </Button>
                    }
                  />
                ) : (
                  <Results labs={labs} />
                )}
              </div>
            </Panel>
          );
        }}
      </QueryStatus>
    </div>
  );
}
