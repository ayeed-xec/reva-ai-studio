import { useInfiniteQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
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
        return (
          <Panel title="History of role changes" flush>
            {changes.length === 0 ? (
              <EmptyState
                title="No changes yet"
                detail="Every time a role is created, changed or given to someone, a sentence about it appears here."
              />
            ) : (
              <Table
                caption="History of role changes"
                rows={changes}
                rowKey={(change) => change.id}
                columns={[
                  { header: 'What happened', cell: (change) => describeChange(change, places) },
                  { header: 'When', cell: (change) => momentText(change.at) },
                ]}
              />
            )}
            {history.hasNextPage ? (
              <div className="p-3">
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
          </Panel>
        );
      }}
    </QueryStatus>
  );
}
