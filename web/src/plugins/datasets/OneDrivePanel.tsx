import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  connectOneDrive,
  datasetsKey,
  disconnectOneDrive,
  driveItemsQuery,
  importFromOneDrive,
  importsQuery,
  onedriveKey,
  onedriveQuery,
  size,
  type DriveImport,
  type DriveItem,
} from './api';

interface Folder {
  id: string;
  name: string;
}

const importTones = { waiting: 'info', copying: 'info', done: 'ok', failed: 'err' } as const;
const importLabels = { waiting: 'Waiting to start', copying: 'Copying', done: 'Copied', failed: 'Did not finish' } as const;

function Imports() {
  const imports = useQuery(importsQuery);
  const queryClient = useQueryClient();
  const finished = imports.data?.filter((entry) => entry.status === 'done').length ?? 0;
  useEffect(() => {
    if (finished > 0) {
      void queryClient.invalidateQueries({ queryKey: datasetsKey, exact: true });
    }
  }, [finished, queryClient]);
  if (imports.data === undefined || imports.data.length === 0) {
    return null;
  }
  return (
    <Table
      caption="Your OneDrive copies"
      rows={imports.data}
      rowKey={(entry) => entry.id}
      columns={[
        { header: 'From OneDrive', cell: (entry: DriveImport) => entry.item_name },
        {
          header: 'Progress',
          cell: (entry: DriveImport) => (
            <div className="flex flex-col gap-1">
              <Pill tone={importTones[entry.status]}>{importLabels[entry.status]}</Pill>
              {entry.message === null ? null : <span className="text-xs text-muted">{entry.message}</span>}
            </div>
          ),
        },
        {
          header: 'Dataset',
          cell: (entry: DriveImport) =>
            entry.dataset_id === null ? '' : (
              <Link to={`/datasets/${entry.dataset_id}`} className="text-action">
                Open
              </Link>
            ),
        },
      ]}
    />
  );
}

function Browser() {
  const [path, setPath] = useState<readonly Folder[]>([]);
  const folder = path.at(-1) ?? null;
  const items = useQuery(driveItemsQuery(folder?.id ?? null));
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const copy = useMutation({
    mutationFn: (item: DriveItem) => importFromOneDrive(item.id),
    onSuccess: async (_, item) => {
      show(`Copying ${item.name}. It becomes one of your private datasets when it is done.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: [...onedriveKey, 'imports'] });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  return (
    <div className="flex flex-col gap-3">
      <nav aria-label="OneDrive folders" className="flex flex-wrap items-center gap-1 text-sm">
        <button
          type="button"
          className="text-action"
          onClick={() => {
            setPath([]);
          }}
        >
          My files
        </button>
        {path.map((step, index) => (
          <span key={step.id} className="flex items-center gap-1">
            <span aria-hidden="true">/</span>
            <button
              type="button"
              className="text-action"
              onClick={() => {
                setPath(path.slice(0, index + 1));
              }}
            >
              {step.name}
            </button>
          </span>
        ))}
      </nav>
      <QueryStatus query={items} loading="Opening the folder" failure="OneDrive could not be read">
        {(list) =>
          list.length === 0 ? (
            <p className="text-sm text-muted">This folder is empty.</p>
          ) : (
            <Table
              caption={`OneDrive: ${folder?.name ?? 'My files'}`}
              rows={list}
              rowKey={(item) => item.id}
              columns={[
                {
                  header: 'Name',
                  cell: (item: DriveItem) =>
                    item.folder ? (
                      <button
                        type="button"
                        className="text-action"
                        onClick={() => {
                          setPath([...path, { id: item.id, name: item.name }]);
                        }}
                      >
                        {item.name}/
                      </button>
                    ) : (
                      item.name
                    ),
                },
                {
                  header: 'Size',
                  numeric: true,
                  cell: (item: DriveItem) =>
                    item.folder ? `${String(item.children)} items` : size(item.bytes),
                },
                {
                  header: 'Copy',
                  cell: (item: DriveItem) => (
                    <Button
                      size="sm"
                      disabled={copy.isPending}
                      aria-label={`Copy ${item.name} to my datasets`}
                      onClick={() => {
                        copy.mutate(item);
                      }}
                    >
                      Copy to my datasets
                    </Button>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </div>
  );
}

export function OneDrivePanel() {
  const status = useQuery(onedriveQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const connect = useMutation({
    mutationFn: connectOneDrive,
    onSuccess: (open) => {
      window.location.assign(open);
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const disconnect = useMutation({
    mutationFn: disconnectOneDrive,
    onSuccess: async () => {
      show('OneDrive is disconnected. The studio no longer keeps your Microsoft permission.', 'ok');
      await queryClient.invalidateQueries({ queryKey: onedriveKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  const linked = typeof status.data?.drive_owner === 'string';
  if (status.data?.state === 'off' && !linked) {
    return null;
  }
  return (
    <Panel
      title="Import from OneDrive"
      actions={
        linked ? (
          <ConfirmButton
            disabled={disconnect.isPending}
            title="Disconnect OneDrive?"
            detail="The studio forgets your Microsoft permission. Datasets you already copied stay here."
            confirm="Disconnect"
            danger
            onConfirm={() => {
              disconnect.mutate();
            }}
          >
            Disconnect OneDrive
          </ConfirmButton>
        ) : null
      }
    >
      <QueryStatus query={status} loading="Checking OneDrive" failure="OneDrive could not be checked">
        {(drive) => {
          switch (drive.state) {
            case 'off':
              return (
                <p className="text-sm text-muted">
                  Your administrator has turned off OneDrive import. The studio still keeps your Microsoft permission
                  for {drive.drive_owner ?? 'your OneDrive'} until you disconnect.
                </p>
              );
            case 'needs_microsoft_sign_in':
              return (
                <p className="text-sm text-muted">
                  OneDrive import works once the studio uses Microsoft sign-in. Ask the AI Lab administrators.
                </p>
              );
            case 'not_connected':
              return (
                <div className="flex max-w-[64ch] flex-col items-start gap-4 text-sm">
                  <p>
                    Copy files or folders from your OneDrive into your datasets. Microsoft asks you once to let the
                    studio read your files; the studio never changes or deletes them.
                  </p>
                  <Button
                    disabled={connect.isPending}
                    onClick={() => {
                      connect.mutate();
                    }}
                  >
                    Connect OneDrive
                  </Button>
                </div>
              );
            case 'connected':
              return (
                <div className="flex flex-col gap-4">
                  <p className="text-sm text-muted">
                    Connected to {drive.drive_owner ?? 'your OneDrive'}. Copies count towards your storage and start as
                    private datasets.
                  </p>
                  <Browser />
                  <Imports />
                </div>
              );
          }
        }}
      </QueryStatus>
    </Panel>
  );
}
