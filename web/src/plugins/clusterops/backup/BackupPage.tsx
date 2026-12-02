import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { volumesQuery, type ClusterAction, type ClusterVolume } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';

export default function BackupPage() {
  const volumes = useQuery(volumesQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const columns = [
    {
      header: 'Volume',
      cell: (volume: ClusterVolume) => volume.claim ?? volume.name,
    },
    {
      header: 'Size',
      cell: (volume: ClusterVolume) => (volume.size_gb === null ? '' : `${String(volume.size_gb)} GB`),
      numeric: true,
    },
    {
      header: 'State',
      cell: (volume: ClusterVolume) =>
        volume.attached ? (
          volume.healthy ? (
            <Pill tone="ok">In use, healthy</Pill>
          ) : (
            <Pill tone="warn">In use, not fully healthy</Pill>
          )
        ) : (
          <Pill>Not in use</Pill>
        ),
    },
    {
      header: 'Used by',
      cell: (volume: ClusterVolume) => volume.used_by.join(', '),
    },
    {
      header: 'Snapshots',
      cell: (volume: ClusterVolume) =>
        volume.last_snapshot === null ? 'None' : `${String(volume.snapshots)}, last ${volume.last_snapshot}`,
    },
    {
      header: 'Snapshot',
      cell: (volume: ClusterVolume) =>
        volume.attached ? (
          <Button
            onClick={() => {
              setChange({
                kind: 'snapshot_volume',
                namespace: volume.namespace,
                volume: volume.name,
              });
            }}
          >
            {`Take a snapshot of ${volume.claim ?? volume.name}`}
          </Button>
        ) : (
          'Only for volumes in use'
        ),
    },
  ];
  return (
    <>
      <PageHead
        title="Backups"
        subtitle="Take a snapshot of a volume before a risky change. For a copy outside the cluster, or to restore one, follow the runbook Back up a volume off the cluster."
      />
      <ConsoleLinks />
      {change === null ? null : (
        <ChangePanel
          action={change}
          onClose={() => {
            setChange(null);
          }}
        />
      )}
      <QueryStatus query={volumes} loading="Loading the volumes" failure="The volumes could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="The cluster lists no Longhorn volumes"
              detail="Check that Longhorn is installed and that the studio's access key may list its volumes."
            />
          ) : (
            <Table
              caption="Volumes"
              columns={columns}
              rows={list}
              rowKey={(volume) => `${volume.namespace}/${volume.name}`}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
