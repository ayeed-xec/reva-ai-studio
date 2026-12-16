import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate, useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  addVersion,
  datasetQuery,
  datasetsKey,
  deleteDataset,
  kindLabels,
  retrySync,
  setHidden,
  setInAidaptiv,
  setInNotebook,
  size,
  updateDataset,
  upload,
  type Dataset,
  type DatasetDetail,
  type DatasetDetails,
  type DatasetSync,
} from './api';
import { DetailsForm } from './DetailsForm';
import { FilePicker } from './FilePicker';
import { Preview } from './Preview';
import { formatDateTime } from '../../ui/formatDate';

const originLabels = { upload: 'Upload', onedrive: 'OneDrive', kaggle: 'Kaggle' } as const;

function when(timestamp: string) {
  return formatDateTime(timestamp);
}

function useRefresh() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: datasetsKey });
}

function NotebookPanel({ dataset }: { dataset: Dataset }) {
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const toggle = useMutation({
    mutationFn: () => setInNotebook(dataset.id, !dataset.in_notebook),
    onSuccess: async () => {
      show(
        dataset.in_notebook
          ? `${dataset.name} is taken out of your notebook. Restart your notebook server for it to go.`
          : `${dataset.name} will be at ${dataset.notebook_path} the next time your notebook server starts.`,
        'ok',
      );
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Panel title="Use it">
      <div className="flex flex-col gap-3 text-sm">
        <p>
          In your notebook the files are read-only at <code className="font-mono">{dataset.notebook_path}</code>. In a
          training job, add <code className="font-mono">{dataset.slug}</code> under Datasets and read them from{' '}
          <code className="font-mono">/datasets/{dataset.slug}/</code>.
        </p>
        <div>
          <Button
            variant={dataset.in_notebook ? 'secondary' : 'primary'}
            disabled={toggle.isPending || dataset.version === null}
            onClick={() => {
              toggle.mutate();
            }}
          >
            {dataset.in_notebook ? 'Take out of my notebook' : 'Add to notebook'}
          </Button>
        </div>
      </div>
    </Panel>
  );
}

const syncTones: Record<DatasetSync['status'], PillTone> = {
  copying: 'info',
  ready: 'ok',
  retrying: 'warn',
  failed: 'err',
  removing: 'neutral',
};

const syncLabels: Record<DatasetSync['status'], string> = {
  copying: 'Copying',
  ready: 'Ready',
  retrying: 'Trying again',
  failed: 'Copy failed',
  removing: 'Removing',
};

function SyncState({ label, sync }: { label: string; sync: DatasetSync }) {
  return (
    <div className="flex flex-col gap-1">
      <p className="flex items-center gap-2">
        <span className="text-muted">{label}</span>
        <Pill tone={syncTones[sync.status]}>{syncLabels[sync.status]}</Pill>
        <span>{sync.words}</span>
      </p>
      {sync.path === null ? null : (
        <p>
          aiDAPTIV pods read it from <code className="font-mono">{sync.path}</code>.
        </p>
      )}
      {sync.reason === null ? null : <p className="text-xs text-muted">Reason: {sync.reason}</p>}
    </div>
  );
}

function GpuPanel({ detail }: { detail: DatasetDetail }) {
  const { dataset } = detail;
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const retry = useMutation({
    mutationFn: () => retrySync(dataset.id),
    onSuccess: async () => {
      show(`The copy of ${dataset.name} is being tried again.`, 'ok');
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const mark = useMutation({
    mutationFn: () => setInAidaptiv(dataset.id, !dataset.aidaptiv.marked),
    onSuccess: async () => {
      show(
        dataset.aidaptiv.marked
          ? `${dataset.name} will be taken out of the aiDAPTIV dataset folder.`
          : `${dataset.name} is being copied to the aiDAPTIV dataset folder.`,
        'ok',
      );
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const offerMark = dataset.aidaptiv.can_mark || dataset.aidaptiv.marked;
  if (detail.gpu === null && detail.aidaptiv === null && !offerMark) {
    return null;
  }
  return (
    <Panel title="GPU copies">
      <div className="flex flex-col gap-3 text-sm">
        {detail.gpu === null ? null : <SyncState label="GPU cluster" sync={detail.gpu} />}
        {detail.aidaptiv === null ? null : <SyncState label="aiDAPTIV" sync={detail.aidaptiv} />}
        {detail.can_retry_sync ? (
          <div>
            <Button
              disabled={retry.isPending}
              onClick={() => {
                retry.mutate();
              }}
            >
              Try again
            </Button>
          </div>
        ) : null}
        {offerMark ? (
          <div className="flex flex-col gap-2">
            <p className="text-muted">
              Everyone who uses aiDAPTIV sees the same dataset folder, so only datasets shared with everyone at REVA and AI Lab library datasets
              can go there. Private and hidden datasets never do.
            </p>
            <div>
              <Button
                variant={dataset.aidaptiv.marked ? 'secondary' : 'primary'}
                disabled={mark.isPending}
                onClick={() => {
                  mark.mutate();
                }}
              >
                {dataset.aidaptiv.marked ? 'Stop using in aiDAPTIV' : 'Use in aiDAPTIV'}
              </Button>
            </div>
          </div>
        ) : null}
      </div>
    </Panel>
  );
}

function NewVersion({ dataset }: { dataset: Dataset }) {
  const [files, setFiles] = useState<File[]>([]);
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const send = useMutation({
    mutationFn: async () => addVersion(dataset.id, await upload(files, () => undefined)),
    onSuccess: async (added) => {
      show(`Saved as version ${String(added.version)}. Earlier versions are kept.`, 'ok');
      setFiles([]);
      await refresh();
    },
  });
  return (
    <div className="flex flex-col gap-2">
      <FilePicker label="Upload a new version" files={files} onChange={setFiles} />
      {send.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {send.error.message}
        </p>
      )}
      <div>
        <Button
          disabled={files.length === 0 || send.isPending}
          onClick={() => {
            send.mutate();
          }}
        >
          {send.isPending ? 'Sending the files' : 'Save as a new version'}
        </Button>
      </div>
    </div>
  );
}

function Versions({ detail, chosen, onChoose }: { detail: DatasetDetail; chosen: number; onChoose: (version: number) => void }) {
  return (
    <Panel title="Versions">
      <div className="flex flex-col gap-4">
        <Table
          caption="Versions"
          rows={detail.versions}
          rowKey={(version) => String(version.version)}
          columns={[
            {
              header: 'Version',
              cell: (version) =>
                version.version === chosen ? (
                  `v${String(version.version)} (shown)`
                ) : (
                  <button
                    type="button"
                    className="text-action"
                    onClick={() => {
                      onChoose(version.version);
                    }}
                  >
                    v{version.version}
                  </button>
                ),
            },
            { header: 'Added', cell: (version) => when(version.created_at) },
            { header: 'From', cell: (version) => originLabels[version.origin] },
            { header: 'Files', numeric: true, cell: (version) => String(version.files) },
            { header: 'Size', numeric: true, cell: (version) => size(version.bytes) },
            {
              header: 'GPU jobs',
              cell: (version) =>
                version.gpu === null ? '' : <Pill tone={syncTones[version.gpu.status]}>{syncLabels[version.gpu.status]}</Pill>,
            },
          ]}
        />
        {detail.dataset.you.mine ? <NewVersion dataset={detail.dataset} /> : null}
      </div>
    </Panel>
  );
}

function HidePanel({ detail }: { detail: DatasetDetail }) {
  const { dataset } = detail;
  const [reason, setReason] = useState('');
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const change = useMutation({
    mutationFn: () => setHidden(dataset.id, !dataset.hidden, reason.trim()),
    onSuccess: async () => {
      show(dataset.hidden ? `${dataset.name} is visible again.` : `${dataset.name} is hidden from everyone but its owner.`, 'ok');
      setReason('');
      await refresh();
    },
  });
  return (
    <Panel title={dataset.hidden ? 'Show it again' : 'Hide it'}>
      <form
        aria-label={dataset.hidden ? 'Show the dataset again' : 'Hide the dataset'}
        className="flex flex-col gap-3"
        onSubmit={(event) => {
          event.preventDefault();
          change.mutate();
        }}
      >
        <Field label="Reason" hint="Recorded with your name and shown to the owner.">
          {(control) => (
            <TextInput
              {...control}
              required
              maxLength={500}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          )}
        </Field>
        {change.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {change.error.message}
          </p>
        )}
        <div>
          <Button type="submit" disabled={change.isPending}>
            {dataset.hidden ? 'Show the dataset' : 'Hide the dataset'}
          </Button>
        </div>
        {detail.history.length === 0 ? null : (
          <ul aria-label="Hide and show history" className="flex flex-col gap-1 text-xs text-muted">
            {detail.history.map((entry) => (
              <li key={`${entry.at}-${entry.action}`}>
                {entry.action === 'hidden' ? 'Hidden' : 'Shown'} by {entry.by}, {when(entry.at)}: {entry.reason}
              </li>
            ))}
          </ul>
        )}
      </form>
    </Panel>
  );
}

function OwnerPanel({ dataset }: { dataset: Dataset }) {
  const [editing, setEditing] = useState(false);
  const refresh = useRefresh();
  const navigate = useNavigate();
  const show = useToasts((state) => state.show);
  const save = useMutation({
    mutationFn: (details: DatasetDetails) => updateDataset(dataset.id, details),
    onSuccess: async () => {
      show('The details are saved.', 'ok');
      setEditing(false);
      await refresh();
    },
  });
  const remove = useMutation({
    mutationFn: () => deleteDataset(dataset.id),
    onSuccess: async () => {
      show(`${dataset.name} and all its versions are deleted.`, 'ok');
      await refresh();
      await navigate('/datasets');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Panel
      title="Details"
      actions={
        editing ? null : (
          <div className="flex gap-2">
            <Button
              onClick={() => {
                setEditing(true);
              }}
            >
              Edit the details
            </Button>
            <ConfirmButton
              danger
              disabled={remove.isPending}
              title={`Delete ${dataset.name}?`}
              detail="Its versions are deleted too. This cannot be undone."
              confirm="Delete"
              onConfirm={() => {
                remove.mutate();
              }}
            >
              Delete
            </ConfirmButton>
          </div>
        )
      }
    >
      {editing ? (
        <DetailsForm
          label="Edit the details"
          initial={{
            name: dataset.name,
            description: dataset.description,
            source: dataset.source,
            licence: dataset.licence,
            kind: dataset.kind,
            personal_data: dataset.personal_data,
            batch_ids: dataset.batches.map((batch) => batch.id),
          }}
          submitLabel="Save the details"
          busyLabel="Saving"
          busy={save.isPending}
          failure={save.error?.message}
          onSubmit={(details) => {
            save.mutate(details);
          }}
        />
      ) : (
        <Facts dataset={dataset} />
      )}
    </Panel>
  );
}

function Facts({ dataset }: { dataset: Dataset }) {
  const facts: [string, string][] = [
    ['Who sees it', kindLabels[dataset.kind]],
    ['Added by', dataset.owner],
    ['Where it comes from', dataset.source === '' ? 'Not given' : dataset.source],
    ['Licence', dataset.licence ?? 'Not given'],
    ['Personal data', dataset.personal_data ? 'Yes, so it stays private' : 'No'],
    ['Size', `${size(dataset.bytes)} in ${String(dataset.files)} ${dataset.files === 1 ? 'file' : 'files'}`],
  ];
  if (dataset.batches.length > 0) {
    facts.push(['Batches', dataset.batches.map((batch) => batch.name).join(', ')]);
  }
  return (
    <dl className="grid grid-cols-[max-content_1fr] gap-x-4 gap-y-1 text-sm">
      {facts.map(([term, value]) => (
        <div key={term} className="contents">
          <dt className="text-muted">{term}</dt>
          <dd>{value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Page({ detail }: { detail: DatasetDetail }) {
  const { dataset } = detail;
  const newest = dataset.version ?? 1;
  const [chosen, setChosen] = useState(newest);
  const version = detail.versions.some((entry) => entry.version === chosen) ? chosen : newest;
  return (
    <>
      <PageHead title={dataset.name} {...(dataset.description === '' ? {} : { subtitle: dataset.description })} />
      <div className="mt-4 flex flex-col gap-4">
        {dataset.hidden ? (
          <p role="status" className="flex items-center gap-2 rounded-box border border-line bg-warn-bg px-3 py-2 text-sm text-warn">
            <Pill tone="warn">Hidden</Pill>
            {dataset.hidden_reason ?? 'Hidden by an administrator or faculty member.'}
          </p>
        ) : null}
        <NotebookPanel dataset={dataset} />
        <GpuPanel detail={detail} />
        <Panel title={`Preview of v${String(version)}`}>
          <Preview id={dataset.id} version={version} />
        </Panel>
        <Versions detail={detail} chosen={version} onChoose={setChosen} />
        {dataset.you.mine ? (
          <OwnerPanel dataset={dataset} />
        ) : (
          <Panel title="Details">
            <Facts dataset={dataset} />
          </Panel>
        )}
        {dataset.you.can_hide ? <HidePanel detail={detail} /> : null}
      </div>
    </>
  );
}

export default function DatasetPage() {
  const { id = '' } = useParams();
  const detail = useQuery(datasetQuery(id));
  return (
    <QueryStatus query={detail} loading="Loading the dataset" failure="The dataset could not be loaded">
      {(loaded) => <Page key={loaded.dataset.id} detail={loaded} />}
    </QueryStatus>
  );
}
