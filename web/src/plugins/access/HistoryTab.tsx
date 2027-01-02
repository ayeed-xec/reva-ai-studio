import { useInfiniteQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { EmptyState } from '../../ui/states';
import { describeChange } from './describeChange';
import { historyQuery } from './api';
import { momentText, usePlaces } from './places';

export function HistoryTab() {
  const history = useInfiniteQuery(historyQuery);
  const places = usePlaces();
  return (
    <QueryStatus query={history} loading="Loading the history" failure="The history could not be loaded">
      {(pages) => {
        const changes = pages.pages.flatMap((page) => page.changes);
        if (changes.length === 0) {
          return (
            <EmptyState
              title="No changes yet"
              detail="Every time a role is created, changed or given to someone, it is recorded here."
            />
          );
        }
        return (
          <div className="flex flex-col gap-6">
            <ul
              aria-label="History of role changes"
              className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell"
            >
              {changes.map((change) => (
                <li
                  key={change.id}
                  className="flex flex-col gap-1 px-6 py-4 text-sm sm:flex-row sm:items-baseline sm:justify-between sm:gap-8"
                >
                  <span className="text-ink">{describeChange(change, places)}</span>
                  <time dateTime={change.at} className="shrink-0 whitespace-nowrap text-muted">
                    {momentText(change.at)}
                  </time>
                </li>
              ))}
            </ul>
            {history.hasNextPage ? (
              <div className="flex justify-center">
                <Button
                  disabled={history.isFetchingNextPage}
                  onClick={() => {
                    void history.fetchNextPage();
                  }}
                >
                  Show older changes
                </Button>
              </div>
            ) : null}
          </div>
        );
      }}
    </QueryStatus>
  );
}
