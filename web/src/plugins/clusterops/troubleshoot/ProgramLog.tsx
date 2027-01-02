import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Panel } from '../../../ui/Panel';
import { logQuery } from '../api';

export function ProgramLog({ namespace, name }: { namespace: string; name: string }) {
  const [open, setOpen] = useState(false);
  const log = useQuery({ ...logQuery(namespace, name), enabled: open });
  return (
    <Panel
      title="Its log"
      description="It often names the error that made the program stop."
      actions={
        <Button
          onClick={() => {
            if (open) {
              void log.refetch();
            }
            setOpen(true);
          }}
        >
          {open ? 'Read again' : 'Show the last 200 lines'}
        </Button>
      }
    >
      {open ? (
        <QueryStatus query={log} loading="Reading the log" failure="The log could not be read">
          {(text) =>
            text === '' ? (
              <p className="text-sm text-muted">The log is empty.</p>
            ) : (
              <pre className="max-h-96 overflow-auto rounded-box bg-side p-4 font-mono text-xs">{text}</pre>
            )
          }
        </QueryStatus>
      ) : null}
    </Panel>
  );
}
