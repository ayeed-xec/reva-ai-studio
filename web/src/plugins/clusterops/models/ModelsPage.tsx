import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button, ButtonLink } from '../../../ui/Button';
import { ConfirmButton } from '../../../ui/Dialog';
import { Field, Select, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { formatDateTime } from '../../../ui/formatDate';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import {
  areasQuery,
  discardUpload,
  gigabytes,
  modelFilesQuery,
  uploadsQuery,
  type ClusterAction,
  type ClusterFolder,
  type ClusterServerFiles,
  type ClusterTransfer,
} from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';
import { CheckPills } from './ModelCheck';

const transferWords = {
  starting: { label: 'Starting', tone: 'info' },
  running: { label: 'In progress', tone: 'info' },
  done: { label: 'Done', tone: 'ok' },
  failed: { label: 'Failed', tone: 'err' },
} as const;

const scanWords = {
  running: 'Checking the folders now',
  done: 'Last checked',
  failed: 'The last folder check failed',
  unreadable: 'Log not readable (permission). Last checked',
};

function size(kilobytes: number) {
  const gigabytes = kilobytes / 1_048_576;
  return gigabytes >= 1 ? `${gigabytes.toFixed(1)} GB` : `${String(Math.ceil(kilobytes / 1024))} MB`;
}

export default function ModelsPage() {
  const files = useQuery(modelFilesQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const practice = useQuery(areasQuery).data?.dry_run_only === true;
  const panel =
    change === null ? null : (
      <ChangePanel
        action={change}
        onClose={() => {
          setChange(null);
        }}
      />
    );
  const downloading = change?.kind === 'download_model';
  return (
    <>
      <PageHead
        title="Model files"
        subtitle="Model and dataset folders on each serving server. A folder can be deleted once no engine uses it."
        actions={
          <ButtonLink variant="primary" to="/clusterops/models/add">
            Add a model
          </ButtonLink>
        }
      />
      <ConsoleLinks />
      {downloading ? null : panel}
      <QueryStatus query={files} loading="Loading the model folders" failure="The model folders could not be loaded">
        {(found) =>
          found.servers.length === 0 ? (
            <EmptyState
              title="No server belongs to a serving tier"
              detail="Give a server the student or researcher group on the Servers page; its model folders then show here."
              action={
                <ButtonLink variant="primary" to="/clusterops/servers">
                  Go to the servers
                </ButtonLink>
              }
            />
          ) : (
            <>
              <Transfers transfers={found.transfers} />
              {found.servers.map((server) => (
                <ServerFolders key={server.server} server={server} onChange={setChange} />
              ))}
              <Uploads practice={practice} />
              <DownloadForm servers={found.servers} tokenSaved={found.hugging_face_token} onChange={setChange} />
              {downloading ? panel : null}
            </>
          )
        }
      </QueryStatus>
    </>
  );
}

function ServerFolders({
  server,
  onChange,
}: {
  server: ClusterServerFiles;
  onChange: (action: ClusterAction) => void;
}) {
  const scan = server.scan;
  const scanned = scan === null ? null : `${scanWords[scan.state]}: ${formatDateTime(scan.at)}`;
  return (
    <Panel
      title={server.server}
      description={`Serves the ${server.tier} tier. ${scanned ?? 'The folders have not been checked yet'}.`}
      actions={
        <Button
          onClick={() => {
            onChange({ kind: 'scan_model_folders', server: server.server });
          }}
        >
          Check folder sizes
        </Button>
      }
      flush={scan !== null && scan.folders.length > 0}
    >
      {scan === null ? (
        <p className="text-sm text-muted">
          Press Check folder sizes: a small helper reads the folders and the list shows here within a minute.
        </p>
      ) : scan.folders.length === 0 ? (
        <p className="max-w-[80ch] text-sm text-muted">
          {scan.state === 'unreadable'
            ? "The check ran, but the studio's cluster account may not read its log (pods/log), so the folders cannot be listed. Ask the cluster administrator for get pods/log (RUNBOOK 9.13)."
            : 'No model or dataset folders were found. Choose Add a model to download one from Hugging Face or upload one from your computer.'}
        </p>
      ) : (
        <Rows label={`Folders on ${server.server}. ${scanned ?? ''}`}>
          {scan.folders.map((folder) => (
            <FolderRow
              key={`${folder.kind}/${folder.name}`}
              folder={folder}
              onDelete={() => {
                onChange({
                  kind: 'remove_model_folder',
                  server: server.server,
                  folder: folder.name,
                  dataset: folder.kind === 'dataset',
                });
              }}
            />
          ))}
        </Rows>
      )}
    </Panel>
  );
}

function FolderRow({ folder, onDelete }: { folder: ClusterFolder; onDelete: () => void }) {
  const used = folder.used_by.length > 0;
  return (
    <Row
      title={folder.name}
      note={
        used ? (
          <>
            Used by <span className="font-mono text-xs">{folder.used_by.join(', ')}</span>
          </>
        ) : (
          'Not used by any engine'
        )
      }
      status={folder.kind === 'model' ? <CheckPills check={folder.check} /> : undefined}
      facts={
        <>
          <span className="block text-text">{size(folder.size_kb)}</span>
          {folder.kind === 'model' ? 'Model' : 'Dataset'}
        </>
      }
      actions={
        used ? undefined : (
          <Button size="sm" aria-label={`Delete ${folder.name}`} onClick={onDelete}>
            Delete
          </Button>
        )
      }
    />
  );
}

function Transfers({ transfers }: { transfers: ClusterTransfer[] }) {
  if (transfers.length === 0) {
    return null;
  }
  return (
    <Panel title="Downloads and copies" description="Press Check folder sizes when one is done." flush>
      <Rows label="Recent downloads and copies">
        {transfers.map((transfer) => (
          <Row
            key={transfer.job}
            title={transfer.folder}
            note={
              <>
                {`${transfer.kind === 'download' ? 'Download' : 'Copy'} to ${transfer.server}`}
                {transfer.note === null ? null : <span className="block text-text">{transfer.note}</span>}
              </>
            }
            status={<Pill tone={transferWords[transfer.state].tone}>{transferWords[transfer.state].label}</Pill>}
            facts={transfer.progress_kb === null ? undefined : `${gigabytes(transfer.progress_kb * 1024)} arrived`}
          />
        ))}
      </Rows>
    </Panel>
  );
}

function Uploads({ practice }: { practice: boolean }) {
  const uploads = useQuery(uploadsQuery);
  const queryClient = useQueryClient();
  const discard = useMutation({
    mutationFn: discardUpload,
    onSuccess: () => queryClient.invalidateQueries({ queryKey: uploadsQuery.queryKey }),
  });
  const list = uploads.data?.uploads ?? [];
  if (list.length === 0) {
    return null;
  }
  return (
    <Panel
      title="Uploaded models"
      description="Kept in the studio's staging folder. Discard one once it is copied to its tier, to free the space."
      flush
    >
      <Rows label="Uploaded models">
        {list.map((upload) => (
          <Row
            key={upload.id}
            title={upload.folder}
            note={
              upload.copies.length === 0
                ? practice
                  ? 'Not copied: practice mode sends nothing'
                  : 'Not copied yet'
                : upload.copies.map((copy) => `${copy.server}: ${copy.state}`).join(', ')
            }
            status={<CheckPills check={upload.check} />}
            facts={`${gigabytes(upload.received_bytes)} of ${gigabytes(upload.total_bytes)} arrived`}
            actions={
              <ConfirmButton
                size="sm"
                aria-label={`Discard ${upload.folder}`}
                title={`Discard ${upload.folder}?`}
                detail="The uploaded files are deleted from the staging folder. To use them again, upload them again."
                confirm="Discard the upload"
                danger
                disabled={upload.copies.some((copy) => copy.state === 'waiting' || copy.state === 'sending')}
                onConfirm={() => {
                  discard.mutate(upload.id);
                }}
              >
                Discard
              </ConfirmButton>
            }
          />
        ))}
      </Rows>
      {discard.error === null ? null : (
        <p role="alert" className="px-6 py-2 text-sm font-medium text-err">
          {discard.error.message}
        </p>
      )}
    </Panel>
  );
}

function DownloadForm({
  servers,
  tokenSaved,
  onChange,
}: {
  servers: ClusterServerFiles[];
  tokenSaved: boolean;
  onChange: (action: ClusterAction) => void;
}) {
  const [server, setServer] = useState(servers[0]?.server ?? '');
  const [repository, setRepository] = useState('');
  const [folder, setFolder] = useState('');
  const [kind, setKind] = useState('model');
  const [secret, setSecret] = useState('');

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onChange({
      kind: 'download_model',
      server,
      repository: repository.trim(),
      folder: folder.trim(),
      dataset: kind === 'dataset',
      token_secret: secret.trim() === '' ? null : secret.trim(),
    });
  }

  return (
    <Panel title="Download from Hugging Face">
      <form aria-label="Download from Hugging Face" onSubmit={submit} className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2">
        <Field label="Server" hint="A model must be on every server whose tier serves it.">
          {(control) => (
            <Select
              {...control}
              value={server}
              options={servers.map((each) => ({
                value: each.server,
                label: `${each.server} (${each.tier})`,
              }))}
              onChange={(event) => {
                setServer(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Kind">
          {(control) => (
            <Select
              {...control}
              value={kind}
              options={[
                { value: 'model', label: 'Model' },
                { value: 'dataset', label: 'Dataset' },
              ]}
              onChange={(event) => {
                setKind(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Hugging Face name" hint="Copy it from the model's page, such as Qwen/Qwen2.5-7B-Instruct.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={repository}
              onChange={(event) => {
                setRepository(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Folder name" hint="Letters, digits, dots, dashes and underscores, such as qwen2.5-7b.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={folder}
              onChange={(event) => {
                setFolder(event.target.value);
              }}
            />
          )}
        </Field>
        <details className="md:col-span-2">
          <summary className="cursor-pointer text-sm font-medium text-ink">
            Gated models only (leave closed for public models)
          </summary>
          <div className="mt-4 grid gap-x-8 gap-y-5 md:grid-cols-2">
            <Field
              label="Token secret"
              hint={
                tokenSaved
                  ? 'Leave empty to use the token saved under Settings, Connections. Or give the name of a cluster secret that holds another token.'
                  : 'Save a token under Administration, Settings, Connections, Hugging Face, or give the name of a cluster secret that holds one. Never paste the token itself here.'
              }
            >
              {(control) => (
                <TextInput
                  {...control}
                  autoComplete="off"
                  value={secret}
                  onChange={(event) => {
                    setSecret(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
        </details>
        <div className="flex justify-end md:col-span-2">
          <Button type="submit">
            Review download
          </Button>
        </div>
      </form>
    </Panel>
  );
}
