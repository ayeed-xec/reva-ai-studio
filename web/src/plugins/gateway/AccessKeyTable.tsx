import { Button } from '../../ui/Button';
import { Table } from '../../ui/Table';
import type { AccessKey } from './api';
import { useRevokeAccessKey } from './useAccessKeys';

function day(at: string) {
  return new Date(at).toLocaleDateString(undefined, { dateStyle: 'medium' });
}

export function AccessKeyTable({ keys }: { keys: readonly AccessKey[] }) {
  const revoking = useRevokeAccessKey();
  return (
    <Table
      caption="Your access keys"
      rows={keys}
      rowKey={(key) => key.id}
      columns={[
        { header: 'Name', cell: (key) => <span className="font-medium text-ink">{key.name}</span> },
        { header: 'Created', cell: (key) => day(key.created_at) },
        { header: 'Last used', cell: (key) => (key.last_used_at === null ? 'Never used' : day(key.last_used_at)) },
        { header: 'Stops working', cell: (key) => day(key.expires_at) },
        {
          header: 'Change',
          cell: (key) => (
            <Button
              aria-label={`Revoke ${key.name}`}
              disabled={revoking.isPending}
              onClick={() => {
                revoking.mutate(key);
              }}
            >
              Revoke
            </Button>
          ),
        },
      ]}
    />
  );
}
