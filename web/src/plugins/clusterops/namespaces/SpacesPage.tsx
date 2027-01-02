import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../../ui/Button';
import { QueryStatus } from '../../../shell/QueryStatus';
import { PageHead } from '../../../ui/PageHead';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { spacesQuery, type ClusterSpace } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';

const columns = [
  {
    header: 'Space',
    cell: (space: ClusterSpace) => (
      <span className="flex flex-col gap-0.5">
        <span className="font-medium text-ink">{space.name}</span>
        <span className="text-xs text-muted">
          {space.watched ? 'Looked after by the studio' : 'Not looked after by the studio'}
        </span>
      </span>
    ),
  },
  {
    header: 'In trouble',
    cell: (space: ClusterSpace) =>
      space.in_trouble === 0 ? 'None' : <Pill tone="err">{`${String(space.in_trouble)} in trouble`}</Pill>,
  },
  { header: 'Programs', cell: (space: ClusterSpace) => String(space.programs), numeric: true },
  { header: 'GPUs', cell: (space: ClusterSpace) => String(space.gpus_in_use), numeric: true },
];

const systemPrefixes = ['kube-', 'cattle-', 'fleet-', 'calico-', 'tigera-'];
const systemNames = new Set(['default', 'local', 'longhorn-system', 'gpu-operator', 'ingress-nginx']);

export function isSystemSpace(space: ClusterSpace) {
  return (
    !space.watched &&
    (systemNames.has(space.name) ||
      space.name.endsWith('-system') ||
      systemPrefixes.some((prefix) => space.name.startsWith(prefix)))
  );
}

function SpaceTables({ list }: { list: readonly ClusterSpace[] }) {
  const [showSystem, setShowSystem] = useState(false);
  const own = list.filter((space) => !isSystemSpace(space));
  const system = list.filter(isSystemSpace);
  return (
    <div className="flex flex-col items-stretch gap-4">
      <Table caption="Spaces" columns={columns} rows={own} rowKey={(space) => space.name} />
      {system.length === 0 ? null : (
        <>
          <div>
            <Button
              aria-expanded={showSystem}
              onClick={() => {
                setShowSystem(!showSystem);
              }}
            >
              {showSystem ? 'Hide system spaces' : `Show system spaces (${String(system.length)})`}
            </Button>
          </div>
          {showSystem ? (
            <>
              <p className="text-sm text-muted">
                The cluster and its add-ons keep their own programs in these spaces. The studio does not look after them.
              </p>
              <Table caption="System spaces" columns={columns} rows={system} rowKey={(space) => space.name} />
            </>
          ) : null}
        </>
      )}
    </div>
  );
}

export default function SpacesPage() {
  const spaces = useQuery(spacesQuery);
  return (
    <>
      <PageHead
        title="Spaces"
        subtitle="Each part of the studio runs in its own space. Programs in trouble are listed on Fix a problem."
      />
      <ConsoleLinks />
      <QueryStatus query={spaces} loading="Loading the spaces" failure="The spaces could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="The cluster lists no spaces"
              detail="Check that the studio's access key may list spaces; ask the cluster administrator if not."
            />
          ) : (
            <SpaceTables list={list} />
          )
        }
      </QueryStatus>
    </>
  );
}
