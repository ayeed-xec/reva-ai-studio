import { useInfiniteQuery } from '@tanstack/react-query';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { auditLogQuery, noAuditFilters, type AuditFilters } from './api';
import { AuditFilterForm } from './AuditFilterForm';
import { AuditTable } from './AuditTable';
import { ExportAudit } from './ExportAudit';

const filterNames = ['actor', 'action', 'from', 'to', 'area', 'anonymous'] as const;

function filtersOf(search: URLSearchParams): AuditFilters {
  return {
    actor: search.get('actor') ?? '',
    action: search.get('action') ?? '',
    from: search.get('from') ?? '',
    to: search.get('to') ?? '',
    area: search.get('area') ?? '',
    anonymous: search.get('anonymous') ?? '',
  };
}

function searchOf(filters: AuditFilters): URLSearchParams {
  return new URLSearchParams(filterNames.filter((name) => filters[name] !== '').map((name) => [name, filters[name]]));
}

function isFiltered(filters: AuditFilters): boolean {
  return filterNames.some((name) => filters[name] !== noAuditFilters[name]);
}

export default function AuditLogPage() {
  const [search, setSearch] = useSearchParams();
  const filters = filtersOf(search);
  const entries = useInfiniteQuery(auditLogQuery(filters));
  return (
    <>
      <PageHead
        title="Audit log"
        subtitle="Every change made through the studio, newest first, with who made it and how it ended. Refused calls from people who were not signed in are left out unless you ask for them. Entries cannot be edited or deleted."
        actions={<ExportAudit filters={filters} />}
      />
      <AuditFilterForm
        key={search.toString()}
        applied={filters}
        onApply={(next) => {
          setSearch(searchOf(next));
        }}
      />
      <QueryStatus query={entries} loading="Loading the audit log" failure="The audit log could not be loaded">
        {({ pages }) => {
          const rows = pages.flatMap((page) => page.entries);
          if (rows.length === 0) {
            return isFiltered(filters) ? (
              <EmptyState title="No entries match these filters" detail="Widen the dates or clear the filters." />
            ) : (
              <EmptyState title="Nothing has been recorded yet" detail="Changes appear here as soon as someone makes one." />
            );
          }
          return (
            <div className="flex flex-col items-start gap-3">
              <AuditTable entries={rows} />
              {entries.hasNextPage ? (
                <Button
                  disabled={entries.isFetchingNextPage}
                  onClick={() => {
                    void entries.fetchNextPage();
                  }}
                >
                  {entries.isFetchingNextPage ? 'Loading older entries' : 'Show older entries'}
                </Button>
              ) : null}
            </div>
          );
        }}
      </QueryStatus>
    </>
  );
}
