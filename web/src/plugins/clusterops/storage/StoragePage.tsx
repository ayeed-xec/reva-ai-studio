import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { reclaimWords, storageQuery, type ClusterAction, type ClusterStorageVolume } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';

function gigabytes(value: number | null) {
  return value === null ? 'Not known' : `${String(value)} GB`;
}

function ExpandForm({
  volume,
  onChange,
}: {
  volume: ClusterStorageVolume;
  onChange: (action: ClusterAction) => void;
}) {
  const [size, setSize] = useState('');
  return (
    <form
      aria-label={`Make ${volume.name} bigger`}
      className="flex items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        onChange({ kind: 'expand_volume', namespace: volume.namespace, volume: volume.name, size_gib: Number(size) });
      }}
    >
      <Field label="New size in GB" hint="It can only grow.">
        {(control) => (
          <TextInput
            {...control}
            inputMode="numeric"
            value={size}
            onChange={(event) => {
              setSize(event.target.value);
            }}
          />
        )}
      </Field>
      <Button type="submit" disabled={size.trim() === ''}>
        Review
      </Button>
    </form>
  );
}

export default function StoragePage() {
  const storage = useQuery(storageQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const [expanding, setExpanding] = useState<string | null>(null);
  const columns = [
    { header: 'Volume', cell: (volume: ClusterStorageVolume) => volume.name },
    { header: 'What it holds', cell: (volume: ClusterStorageVolume) => volume.purpose_words },
    { header: 'Owner', cell: (volume: ClusterStorageVolume) => volume.owner ?? 'Shared' },
    { header: 'Size', cell: (volume: ClusterStorageVolume) => gigabytes(volume.size_gb), numeric: true },
    { header: 'Used', cell: (volume: ClusterStorageVolume) => gigabytes(volume.used_gb), numeric: true },
    { header: 'If deleted', cell: (volume: ClusterStorageVolume) => reclaimWords[volume.reclaim] },
    {
      header: 'Actions',
      cell: (volume: ClusterStorageVolume) => (
        <span className="flex flex-col gap-2">
          <span className="flex flex-wrap gap-2">
            {volume.can_expand ? (
              <Button
                onClick={() => {
                  setExpanding(volume.name);
                }}
              >
                Make bigger
              </Button>
            ) : null}
            {volume.can_snapshot ? (
              <Button
                onClick={() => {
                  setChange({ kind: 'snapshot_volume', namespace: volume.namespace, volume: volume.name });
                }}
              >
                Take a snapshot
              </Button>
            ) : null}
            {volume.can_delete ? (
              <Button
                onClick={() => {
                  setChange({ kind: 'delete_volume', namespace: volume.namespace, volume: volume.name });
                }}
              >
                Delete
              </Button>
            ) : (
              <Pill>Cannot be deleted</Pill>
            )}
          </span>
          {volume.can_delete || volume.not_deletable_because === null ? null : (
            <span className="text-xs text-muted">{volume.not_deletable_because}</span>
          )}
          {expanding === volume.name ? <ExpandForm volume={volume} onChange={setChange} /> : null}
        </span>
      ),
    },
  ];
  return (
    <>
      <PageHead
        title="Storage"
        subtitle="The disks behind the researchers' home folders, the shared files and the monitoring data."
      />
      <ConsoleLinks />
      {change === null ? (
        <QueryStatus query={storage} loading="Loading the storage" failure="The storage could not be loaded">
          {(list) => (
            <div className="flex flex-col gap-4">
              {list.volumes.length === 0 ? (
                <EmptyState title="No storage found" detail="Check that the console can read the cluster." />
              ) : (
                <Table
                  caption="Storage volumes"
                  columns={columns}
                  rows={list.volumes}
                  rowKey={(volume) => `${volume.namespace}/${volume.name}`}
                />
              )}
              <Panel title="Free space on each server">
                {list.longhorn_readable ? (
                  <ul className="list-disc pl-5 text-sm text-text">
                    {list.free_space.map((space) => (
                      <li key={space.server}>
                        {space.server}: {String(space.free_gb)} GB free of {String(space.total_gb)} GB
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="text-sm text-muted">
                    Free space could not be read, so the console cannot check it before growing a volume.
                  </p>
                )}
                {list.usage_readable ? null : (
                  <p className="mt-2 text-sm text-muted">How much of each volume is used could not be read.</p>
                )}
              </Panel>
            </div>
          )}
        </QueryStatus>
      ) : (
        <ChangePanel
          action={change}
          onClose={() => {
            setChange(null);
          }}
        />
      )}
    </>
  );
}
