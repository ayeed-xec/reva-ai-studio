import { Button } from '../../ui/Button';
import { Table } from '../../ui/Table';
import type { AccessKey } from './api';
import { useRevokeAccessKey } from './useAccessKeys';
import { formatDate } from '../../ui/formatDate';
import { RowAction, TwoLines } from './UsageViews';
import { tokens } from './usageApi';

function requests({ usage }: AccessKey) {
  const count = `${tokens(usage.requests)} ${usage.requests === 1 ? 'request' : 'requests'}`;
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
        {
          header: 'Name',
          cell: (key) => (
            <TwoLines
              main={<span className="font-medium">{key.name}</span>}
              more={`Created ${formatDate(key.created_at)}`}
            />
          ),
        },
        {
          header: 'Last used',
          cell: (key) => (key.last_used_at === null ? 'Never used' : formatDate(key.last_used_at)),
        },
        { header: 'Stops working', cell: (key) => formatDate(key.expires_at) },
        {
          header: 'Tokens used',
          numeric: true,
          cell: (key) => (
            <TwoLines main={tokens(key.usage.input_tokens + key.usage.output_tokens)} more={requests(key)} />
          ),
        },
        {
          header: 'Action',
          numeric: true,
          cell: (key) => (
            <RowAction>
              <Button
                size="sm"
                aria-label={`Revoke ${key.name}`}
                disabled={revoking.isPending}
                onClick={() => {
                  revoking.mutate(key);
                }}
              >
                Revoke
              </Button>
            </RowAction>
          ),
        },
      ]}
    />
  );
}
