import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import type { HolderPool } from './api';
import { HolderDesk } from './HolderDesk';
import { useHolderDesk } from './useHolderDesk';

interface HolderDeskScreenProps {
  pool: HolderPool;
  title: string;
  subtitle: string;
  showSlices: boolean;
}

export function HolderDeskScreen({ pool, title, subtitle, showSlices }: HolderDeskScreenProps) {
  const { board, book, joinStandby, act } = useHolderDesk(pool);
  const busy = book.isPending || joinStandby.isPending || act.isPending;
  return (
    <>
      <PageHead title={title} subtitle={subtitle} />
      <QueryStatus query={board} loading="Loading the GPU times" failure="The GPU times could not be loaded">
        {(data) => (
          <HolderDesk
            board={data}
            busy={busy}
            showSlices={showSlices}
            onBook={(startsAt, kind) => {
              book.mutate({ startsAt, kind });
            }}
            onJoinStandby={() => {
              joinStandby.mutate();
            }}
            onAct={(id, action) => {
              act.mutate({ id, action });
            }}
          />
        )}
      </QueryStatus>
    </>
  );
}
