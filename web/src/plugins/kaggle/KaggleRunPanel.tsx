import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import type { NotebookPanelProps } from '../../shell/plugin';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  accountQuery,
  kaggleImportsQuery,
  outputBytes,
  outputFiles,
  pullOutput,
  runOnKaggle,
  runsKey,
  runsQuery,
  size,
  type KaggleRun,
} from './api';
import { formatDateTime } from '../../ui/formatDate';


const runTones = { queued: 'info', running: 'info', complete: 'ok', error: 'err', cancelled: 'warn' } as const;
const runLabels = {
  queued: 'Waiting for a Kaggle GPU',
  running: 'Running on Kaggle',
  complete: 'Finished',
  error: 'Stopped with an error',
  cancelled: 'Cancelled',
} as const;
const outputLabels = {
  none: '',
  waiting: 'Getting ready to pull',
  pulling: 'Pulling the output',
  pulled: 'Output pulled',
  failed: 'Output not pulled',
} as const;

function Warning() {
  return (
    <div role="note" className="rounded-box bg-warn-bg px-4 py-3 text-sm text-text">
      <p className="font-medium text-ink">Before you run on Kaggle</p>
      <ul className="mt-2 flex list-disc flex-col gap-1 pl-5">
        <li>The run uses your own Kaggle GPU quota (about 30 hours a week on a free account), not the college&apos;s GPUs.</li>
        <li>Your notebook and the Kaggle datasets you choose are sent to Kaggle, outside the college. Do not use it for personal or confidential data.</li>
        <li>The notebook is kept private in your Kaggle account. Each run makes a new version of it.</li>
      </ul>
    </div>
  );
}

function RunRow({ run, onServer, place }: { run: KaggleRun; onServer: boolean; place: NotebookPanelProps['place'] }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const pull = useMutation({
    mutationFn: () => pullOutput(run.id),
    onSuccess: async () => {
      show('Pulling the output from Kaggle. It appears here in a moment.', 'ok');
      await queryClient.invalidateQueries({ queryKey: runsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const putHere = useMutation({
    mutationFn: async () => {
      const list = await outputFiles(run.id);
      const files = await Promise.all(
        list.files.map(async (file) => ({ path: `${list.folder}/${file.path}`, bytes: await outputBytes(run.id, file.path) })),
      );
      if (!(await place(files))) {
        throw new Error('Start your notebook first, then press Put in my notebook again.');
      }
      return list.folder;
    },
    onSuccess: (folder) => {
      show(`Put the output in ${folder} in your notebook.`, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const pulled = run.output.status === 'pulled' && run.output.files > 0;
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center gap-2">
        <Pill tone={runTones[run.status]}>{runLabels[run.status]}</Pill>
        {run.output.status === 'none' ? null : (
          <Pill tone={run.output.status === 'failed' ? 'err' : run.output.status === 'pulled' ? 'ok' : 'info'}>
            {outputLabels[run.output.status]}
          </Pill>
        )}
      </div>
      {run.failure === null ? null : <span className="text-xs text-err">{run.failure}</span>}
      {run.output.message === null ? null : <span className="text-xs text-muted">{run.output.message}</span>}
      {pulled ? (
        <span className="text-xs text-muted">
          {String(run.output.files)} files, {size(run.output.bytes)}
        </span>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <ButtonLink size="sm" to={run.url} target="_blank" rel="noopener noreferrer">
          Open on Kaggle
        </ButtonLink>
        {run.status === 'complete' || run.status === 'error' ? (
          <Button
            size="sm"
            disabled={pull.isPending || run.output.status === 'waiting' || run.output.status === 'pulling'}
            onClick={() => {
              pull.mutate();
            }}
          >
            Pull output
          </Button>
        ) : null}
        {pulled && !onServer ? (
          <Button
            size="sm"
            disabled={putHere.isPending}
            onClick={() => {
              putHere.mutate();
            }}
          >
            Put in my notebook
          </Button>
        ) : null}
      </div>
    </div>
  );
}

function when(iso: string) {
  return formatDateTime(iso);
}

export function KaggleRunPanel({ lab, onServer, current, place }: NotebookPanelProps) {
  const rights = useRights();
  const allowed = rights.everywhere('kaggle.gpu');
  const account = useQuery({ ...accountQuery, enabled: allowed });
  const imports = useQuery({ ...kaggleImportsQuery, enabled: allowed && account.data?.state === 'connected' });
  const runs = useQuery({ ...runsQuery(lab), enabled: allowed });
  const [understood, setUnderstood] = useState(false);
  const [gpu, setGpu] = useState(true);
  const [internet, setInternet] = useState(false);
  const [sources, setSources] = useState<readonly string[]>([]);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const run = useMutation({
    mutationFn: async () => {
      const notebook = onServer ? null : await current();
      if (!onServer && notebook === null) {
        throw new Error('Start your notebook first, then press Run on Kaggle GPU again.');
      }
      return runOnKaggle({ lab, notebook, sources, gpu, internet });
    },
    onSuccess: async () => {
      show('Sent to Kaggle. The run starts when Kaggle has a GPU free.', 'ok');
      await queryClient.invalidateQueries({ queryKey: runsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  if (!allowed) {
    return null;
  }
  if (account.data?.state === 'not_connected') {
    return (
      <p className="mt-3 text-sm text-muted">
        Kaggle GPU: connect your Kaggle account on the Datasets page to run this notebook on your own free Kaggle GPU.
      </p>
    );
  }
  const imported = (imports.data ?? []).filter((entry) => entry.status === 'done');
  return (
    <Panel title="Run on Kaggle GPU">
      <div className="flex flex-col gap-5 text-sm">
        <Warning />
        {imported.length === 0 ? null : (
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-2 text-sm font-medium text-ink">Kaggle datasets to attach</legend>
            {imported.map((entry) => (
              <label key={entry.id} className="flex items-center gap-2 text-text">
                <input
                  className="size-4 shrink-0 accent-action"
                  type="checkbox"
                  checked={sources.includes(entry.id)}
                  onChange={() => {
                    setSources((now) => (now.includes(entry.id) ? now.filter((id) => id !== entry.id) : [...now, entry.id]));
                  }}
                />
                {entry.title} ({entry.reference})
              </label>
            ))}
          </fieldset>
        )}
        <div className="flex flex-wrap gap-x-8 gap-y-3">
          <label className="flex items-center gap-2 text-text">
            <input
              className="size-4 shrink-0 accent-action"
              type="checkbox"
              checked={gpu}
              onChange={() => {
                setGpu((now) => !now);
              }}
            />
            Use a GPU
          </label>
          <label className="flex items-center gap-2 text-text">
            <input
              className="size-4 shrink-0 accent-action"
              type="checkbox"
              checked={internet}
              onChange={() => {
                setInternet((now) => !now);
              }}
            />
            Allow internet on Kaggle (for pip install)
          </label>
        </div>
        <label className="flex items-center gap-2 font-medium text-ink">
          <input
            className="size-4 shrink-0 accent-action"
            type="checkbox"
            checked={understood}
            onChange={() => {
              setUnderstood((now) => !now);
            }}
          />
          I understand this uses my own Kaggle quota and sends my notebook and data outside the college
        </label>
        <div className="flex justify-end">
          <Button
            variant="primary"
            disabled={!understood || run.isPending}
            onClick={() => {
              run.mutate();
            }}
          >
            Run on Kaggle GPU
          </Button>
        </div>
        {runs.data === undefined || runs.data.length === 0 ? null : (
          <div className="-mx-6">
          <Table
            caption="Your Kaggle runs of this notebook"
            rows={runs.data}
            rowKey={(entry) => entry.id}
            columns={[
              {
                header: 'Started',
                cell: (entry: KaggleRun) => (
                  <div className="flex flex-col">
                    <span>{when(entry.created_at)}</span>
                    <span className="text-xs text-muted">
                      {entry.version === null ? '' : `Version ${String(entry.version)}, `}
                      {entry.gpu ? 'GPU' : 'no GPU'}
                    </span>
                  </div>
                ),
              },
              {
                header: 'Status',
                cell: (entry: KaggleRun) => <RunRow run={entry} onServer={onServer} place={place} />,
              },
            ]}
          />
          </div>
        )}
      </div>
    </Panel>
  );
}
