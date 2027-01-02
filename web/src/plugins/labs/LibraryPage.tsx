import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useSearchParams } from 'react-router';
import { topicOf } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { Select, type SelectOption } from '../../ui/Field';
import { Icon } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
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
import { LabFilter, SearchInput } from './LabFilter';
import { deviceOf, inSubject, subjectOf, type SubjectChoice } from './labFilters';
import { LabRow, LabRows } from './LabRow';
import { useLabCovers } from './useLabCovers';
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

function onTrack(lab: LibraryLabSummary, track: string) {
  return track === '' || (deviceOf(lab.id) ?? trackLabels[lab.track]).toLowerCase() === track;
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
    <form role="search" aria-label="Search the lab library" onSubmit={submit}>
      <SearchInput label="Search" value={text} onChange={setText}>
        <button type="submit" aria-label="Search" title="Search" className="flex text-ink hover:text-action">
          <Icon name="search" size={16} />
        </button>
      </SearchInput>
    </form>
  );
}

const moreFilterNames: readonly Choice['name'][] = ['year', 'track', 'domain'];

function ChoiceField({ choice, filters, onChange }: { choice: Choice } & Omit<FilterProps, 'facets'>) {
  return (
    <div className="w-full sm:w-56">
      <Select
        aria-label={choice.label}
        value={filters[choice.name]}
        options={[{ value: '', label: choice.any }, ...withCurrent(choice.options, filters[choice.name])]}
        onChange={(event) => {
          onChange({ ...filters, [choice.name]: event.target.value });
        }}
      />
    </div>
  );
}

function Filters({ facets, filters, onChange }: FilterProps) {
  const choices = choicesOf(facets);
  const main = choices.filter((choice) => !moreFilterNames.includes(choice.name));
  const more = choices.filter((choice) => moreFilterNames.includes(choice.name));
  const moreInUse = more.filter((choice) => filters[choice.name] !== '').length;
  return (
    <div className="flex flex-wrap items-center gap-3">
      {main.map((choice) => (
        <ChoiceField key={choice.name} choice={choice} filters={filters} onChange={onChange} />
      ))}
      <details open={moreInUse > 0} className="text-sm open:basis-full">
        <summary className="cursor-pointer px-2 font-medium text-ink">
          {moreInUse > 0 ? `More filters (${String(moreInUse)} in use)` : 'More filters'}
        </summary>
        <div className="mt-3 flex flex-wrap gap-3">
          {more.map((choice) => (
            <ChoiceField key={choice.name} choice={choice} filters={filters} onChange={onChange} />
          ))}
        </div>
      </details>
    </div>
  );
}

function courseSummary(courses: readonly string[]) {
  return courses.length > 2
    ? `${courses[0] ?? ''} and ${String(courses.length - 1)} more`
    : courses.join(', ');
}

function Result({ lab, cover }: { lab: LibraryLabSummary; cover: string | null }) {
  return (
    <LabRow
      cover={cover}
      title={lab.title}
      to={libraryLabPath(lab.id)}
      topic={topicOf(lab.id)?.topic ?? lab.domain}
      facts={[lab.id, deviceOf(lab.id) ?? trackLabels[lab.track], lab.level, lab.time]}
    >
      <div className="flex flex-wrap items-center gap-x-6 gap-y-1 text-sm lg:w-96 lg:flex-nowrap lg:justify-between">
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="text-text">{courseSummary(lab.courses)}</span>
          <span className="text-muted">{yearLabel(lab.year)}</span>
        </span>
        <span className="flex flex-wrap justify-end gap-1">
          {lab.status === 'planned' ? <Pill tone="warn">Planned</Pill> : null}
          {lab.hidden ? <Pill tone="neutral">Hidden from faculty</Pill> : null}
        </span>
      </div>
    </LabRow>
  );
}

function Results({ labs }: { labs: readonly LibraryLabSummary[] }) {
  const coverOf = useLabCovers();
  return (
    <div className="flex flex-col gap-3">
      {labs.some((lab) => lab.status === 'planned') ? (
        <p className="text-sm text-muted">
          Planned labs are still being written. You can read what they will cover, but you cannot use them until an
          administrator uploads the finished lab.
        </p>
      ) : null}
      {labs.some((lab) => lab.hidden) ? (
        <p className="text-sm text-muted">
          Labs hidden from faculty are shown only to administrators. Show them again under Administration, Lab library.
        </p>
      ) : null}
      <LabRows label="Labs in the library">
        {labs.map((lab) => (
          <Result key={lab.id} lab={lab} cover={coverOf(lab.id)} />
        ))}
      </LabRows>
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
  const subject = subjectOf(search.get('subject'));
  const library = useQuery(libraryQuery({ ...filters, track: '' }));

  function apply(next: LibraryFilters, chosen: SubjectChoice = subject) {
    const params = searchOf(next);
    if (chosen !== 'all') {
      params.set('subject', chosen);
    }
    setSearch(params);
  }

  return (
    <>
      <PageHead
        title="Lab library"
        subtitle="Copy a ready-made lab. Your copy is yours to edit and publish."
      />
      <QueryStatus query={library} loading="Loading the lab library" failure="The lab library could not be loaded">
        {({ labs, facets }) => {
          if (labs.length === 0 && (!isFiltered(filters) || facets.years.length === 0)) {
            return <EmptyLibrary />;
          }
          const shown = labs.filter((lab) => inSubject(lab.id, subject) && onTrack(lab, filters.track));
          return (
            <>
              <div className="flex flex-col gap-4">
                <LabFilter
                  codes={labs.map((lab) => lab.id)}
                  subject={subject}
                  onSubject={(chosen) => {
                    apply(filters, chosen);
                  }}
                  search={<SearchBox key={filters.q} filters={filters} onChange={apply} />}
                />
                <Filters facets={facets} filters={filters} onChange={apply} />
              </div>
              {shown.length === 0 ? (
                <EmptyState
                  title="No lab matches these filters"
                  detail="Choose Any for a filter or search for fewer words to see more labs."
                  action={
                    <Button
                      variant="primary"
                      onClick={() => {
                        apply(noLibraryFilters, 'all');
                      }}
                    >
                      Clear filters
                    </Button>
                  }
                />
              ) : (
                <Results labs={shown} />
              )}
            </>
          );
        }}
      </QueryStatus>
    </>
  );
}
