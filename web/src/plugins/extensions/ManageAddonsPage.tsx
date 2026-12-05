import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { AddAddon } from './AddAddon';
import { installationsQuery, type Installation } from './api';
import { InstalledAddon } from './InstalledAddon';

type Flow = { kind: 'closed' } | { kind: 'open'; waiting: Installation | null };

export default function ManageAddonsPage() {
  const installations = useQuery(installationsQuery);
  const [flow, setFlow] = useState<Flow>({ kind: 'closed' });

  function openFlow(waiting: Installation | null) {
    setFlow({ kind: 'open', waiting });
  }

  const addButton = (
    <Button
      variant="primary"
      onClick={() => {
        openFlow(null);
      }}
    >
      Add an add-on
    </Button>
  );

  return (
    <>
      <PageHead
        title="Manage add-ons"
        subtitle="Add-ons are separate services that add pages and features to the studio. Each one only does what you approve, and you can turn it off at any time."
        actions={flow.kind === 'closed' && installations.data?.length !== 0 ? addButton : undefined}
      />
      {flow.kind === 'open' ? (
        <AddAddon
          key={flow.waiting?.id ?? 'new'}
          waiting={flow.waiting}
          onClose={() => {
            setFlow({ kind: 'closed' });
          }}
        />
      ) : null}
      <QueryStatus query={installations} loading="Loading add-ons" failure="The add-ons could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No add-ons yet"
              detail="Add one with the address its developer gave you. Nothing runs until you approve what it asks for."
              action={flow.kind === 'closed' ? addButton : undefined}
            />
          ) : (
            <div className="flex flex-col gap-4">
              {list.map((installation) => (
                <InstalledAddon key={installation.id} installation={installation} onReview={openFlow} />
              ))}
            </div>
          )
        }
      </QueryStatus>
    </>
  );
}
