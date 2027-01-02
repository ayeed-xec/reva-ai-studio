import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Meter } from '../../../ui/Meter';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { reclaimWords, storageQuery, type ClusterAction, type ClusterStorageVolume } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';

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
      className="flex max-w-md flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        onChange({ kind: 'expand_volume', namespace: volume.namespace, volume: volume.name, size_gib: Number(size) });
      }}
    >
      <Field label="New size in GB" hint="It can only grow.">
        {(control) => (
          <TextInput
            {...control}
            type="number"
            min={Math.floor(volume.size_gb ?? 0) + 1}
            step={1}
            required
            value={size}
            onChange={(event) => {
              setSize(event.target.value);
            }}
          />
        )}
      </Field>
      <div>
        <Button type="submit" disabled={size.trim() === ''}>
          Review
        </Button>
      </div>
    </form>
  );
}

function VolumeRow({
  volume,
  expanding,
  onExpand,
  onChange,
}: {
  volume: ClusterStorageVolume;
  expanding: boolean;
  onExpand: () => void;
  onChange: (action: ClusterAction) => void;
}) {
  const target = { namespace: volume.namespace, volume: volume.name };
  return (
    <Row
      title={
        <>
          {volume.purpose_words}{' '}
          <span className="font-normal text-muted">{volume.owner === null ? '(shared)' : `of ${volume.owner}`}</span>
        </>
      }
      code={volume.name}
      note={
        volume.can_delete ? (
          reclaimWords[volume.reclaim]
        ) : (
          <>
            <span className="text-text">Cannot be deleted.</span>{' '}
            {volume.not_deletable_because === null ? null : <span>{volume.not_deletable_because}</span>}
          </>
        )
      }
      facts={
        <>
          <span className="block text-text">{`Size: ${gigabytes(volume.size_gb)}`}</span>
          {`Used: ${gigabytes(volume.used_gb)}`}
        </>
      }
      actions={
        <>
          {volume.can_expand ? (
            <Button size="sm" aria-expanded={expanding} onClick={onExpand}>
              Make bigger
            </Button>
          ) : null}
          {volume.can_snapshot ? (
            <Button
              size="sm"
              onClick={() => {
                onChange({ kind: 'snapshot_volume', ...target });
              }}
            >
              Take a snapshot
            </Button>
          ) : null}
          {volume.can_delete ? (
            <Button
              size="sm"
              variant="ghost"
              onClick={() => {
                onChange({ kind: 'delete_volume', ...target });
              }}
            >
              Delete
            </Button>
          ) : null}
        </>
      }
    >
      {expanding ? <ExpandForm volume={volume} onChange={onChange} /> : null}
    </Row>
  );
}

export default function StoragePage() {
  const storage = useQuery(storageQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const [expanding, setExpanding] = useState<string | null>(null);
  return (
    <>
      <PageHead
        title="Storage"
        subtitle="Home folders, shared files and monitoring data."
      />
      <ConsoleLinks />
      {change === null ? (
        <QueryStatus query={storage} loading="Loading the storage" failure="The storage could not be loaded">
          {(list) => (
            <>
              {list.volumes.length === 0 ? (
                <EmptyState title="No storage found" detail="Check that the console can read the cluster." />
              ) : (
                <Rows label="Storage volumes">
                  {list.volumes.map((volume) => {
                    const id = `${volume.namespace}/${volume.name}`;
                    return (
                      <VolumeRow
                        key={id}
                        volume={volume}
                        expanding={expanding === id}
                        onExpand={() => {
                          setExpanding(expanding === id ? null : id);
                        }}
                        onChange={setChange}
                      />
                    );
                  })}
                </Rows>
              )}
              <Panel title="Free space on each server">
                {list.longhorn_readable ? (
                  <ul aria-label="Free space" className="grid gap-x-10 gap-y-5 text-sm text-text md:grid-cols-2">
                    {list.free_space.map((space) => (
                      <li key={space.server} className="flex flex-col gap-2">
                        <span className="flex flex-wrap justify-between gap-x-4">
                          <span className="font-medium text-ink">{space.server}</span>
                          <span className="text-muted tabular-nums">
                            {`${String(space.free_gb)} GB free of ${String(space.total_gb)} GB`}
                          </span>
                        </span>
                        {space.total_gb > 0 ? (
                          <Meter
                            label={`Space used on ${space.server}`}
                            value={space.total_gb - space.free_gb}
                            max={space.total_gb}
                          />
                        ) : null}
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
            </>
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
