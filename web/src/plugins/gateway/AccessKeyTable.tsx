import { Button } from '../../ui/Button';
import { Table } from '../../ui/Table';
import type { AccessKey } from './api';
import { useRevokeAccessKey } from './useAccessKeys';
import { formatDate } from '../../ui/formatDate';
import { tokens } from './usageApi';

function day(at: string) {
  return formatDate(at);
}

function requests({ usage }: AccessKey) {
  const count = tokens(usage.requests);
  return usage.refused === 0 ? count : `${count} (${tokens(usage.refused)} refused)`;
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
        { header: 'Requests', numeric: true, cell: requests },
        {
          header: 'Tokens used',
          numeric: true,
          cell: (key) => tokens(key.usage.input_tokens + key.usage.output_tokens),
        },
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
