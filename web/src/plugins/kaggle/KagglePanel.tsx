import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { StudioApiError } from '../../api/client';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  accountKey,
  accountQuery,
  libraryKey,
  connectKaggle,
  disconnectKaggle,
  importFromKaggle,
  importsKey,
  kaggleImportsQuery,
  kaggleKey,
  readKaggleJson,
  searchQuery,
  size,
  type KaggleDataset,
  type KaggleImport,
} from './api';

const importTones = { waiting: 'info', downloading: 'info', unpacking: 'info', done: 'ok', failed: 'err' } as const;
const importLabels = {
  waiting: 'Waiting to start',
  downloading: 'Downloading',
  unpacking: 'Unpacking',
  done: 'Imported',
  failed: 'Did not finish',
} as const;

function progress(entry: KaggleImport) {
  if (entry.status !== 'downloading' || entry.bytes === 0) {
    return null;
  }
  const percent = Math.min(100, Math.round((entry.received_bytes / entry.bytes) * 100));
  return `${size(entry.received_bytes)} of ${size(entry.bytes)} (${String(percent)}%)`;
}

function Imports() {
  const imports = useQuery(kaggleImportsQuery);
  const queryClient = useQueryClient();
  const finished = imports.data?.filter((entry) => entry.status === 'done').length ?? 0;
  useEffect(() => {
    if (finished > 0) {
      void queryClient.invalidateQueries({ queryKey: libraryKey, exact: true });
    }
  }, [finished, queryClient]);
  if (imports.data === undefined || imports.data.length === 0) {
    return null;
  }
  return (
    <div className="-mx-6">
    <Table
      caption="Your Kaggle imports"
      rows={imports.data}
      rowKey={(entry) => entry.id}
      columns={[
        {
          header: 'From Kaggle',
          cell: (entry: KaggleImport) => (
            <div className="flex flex-col">
              <a href={entry.url} target="_blank" rel="noopener noreferrer" className="text-action">
                {entry.title}
              </a>
              <span className="text-xs text-muted">{entry.reference}</span>
            </div>
          ),
        },
        {
          header: 'Progress',
          cell: (entry: KaggleImport) => (
            <div className="flex flex-col items-start gap-1">
              <Pill tone={importTones[entry.status]}>{importLabels[entry.status]}</Pill>
              {progress(entry) === null ? null : <span className="text-xs text-muted">{progress(entry)}</span>}
              {entry.message === null ? null : <span className="text-xs text-muted">{entry.message}</span>}
            </div>
          ),
        },
        {
          header: 'Dataset',
          cell: (entry: KaggleImport) =>
            entry.dataset_id === null ? (
              ''
            ) : (
              <Link to={`/datasets/${entry.dataset_id}`} className="text-action">
                Open
              </Link>
            ),
        },
      ]}
    />
    </div>
  );
}

function Search() {
  const [words, setWords] = useState('');
  const [search, setSearch] = useState('');
  const [inNotebook, setInNotebook] = useState(true);
  const found = useQuery(searchQuery(search));
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const start = useMutation({
    mutationFn: (reference: string) => importFromKaggle(reference, inNotebook),
    onSuccess: async (started) => {
      show(`Importing ${started.title}. It becomes one of your private datasets when it is done.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: importsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    setSearch(words.trim());
  };

  return (
    <div className="flex flex-col gap-3">
      <form className="flex flex-wrap items-end gap-2" onSubmit={submit}>
        <div className="min-w-64 flex-1">
          <Field label="Search Kaggle datasets">
            {(control) => (
              <TextInput
                {...control}
                placeholder="A topic, or the address of a kaggle.com dataset"
                value={words}
                onChange={(event) => {
                  setWords(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <Button type="submit">
          Search
        </Button>
        {words.includes('kaggle.com/datasets/') ? (
          <Button
            disabled={start.isPending}
            onClick={() => {
              start.mutate(words.trim());
            }}
          >
            Import this address
          </Button>
        ) : null}
      </form>
      <label className="flex items-center gap-2 text-sm text-text">
        <input
          className="size-4 shrink-0 accent-action"
          type="checkbox"
          checked={inNotebook}
          onChange={() => {
            setInNotebook((now) => !now);
          }}
        />
        Add each import to my notebook. It appears in ~/datasets the next time my notebook starts.
      </label>
      {search === '' ? null : (
        <QueryStatus query={found} loading="Searching Kaggle" failure="Kaggle could not be searched">
          {(result) =>
            result.datasets.length === 0 ? (
              <p className="text-sm text-muted">Kaggle has no datasets that match. Try other words.</p>
            ) : (
              <div className="-mx-6">
              <Table
                caption={`Kaggle datasets for ${search}. You have ${size(result.left_bytes)} of storage left.`}
                rows={result.datasets}
                rowKey={(dataset) => dataset.reference}
                columns={[
                  {
                    header: 'Dataset',
                    cell: (dataset: KaggleDataset) => (
                      <div className="flex flex-col">
                        <a href={dataset.url} target="_blank" rel="noopener noreferrer" className="font-medium text-action">
                          {dataset.title}
                        </a>
                        <span className="text-xs text-muted">{dataset.subtitle ?? dataset.reference}</span>
                      </div>
                    ),
                  },
                  { header: 'Licence', cell: (dataset: KaggleDataset) => dataset.licence ?? 'Not stated' },
                  {
                    header: 'Size',
                    numeric: true,
                    cell: (dataset: KaggleDataset) => (dataset.bytes === null ? '' : size(dataset.bytes)),
                  },
                  {
                    header: 'Import',
                    cell: (dataset: KaggleDataset) =>
                      dataset.fits ? (
                        <Button
                          size="sm"
                          disabled={start.isPending}
                          aria-label={`Import ${dataset.title} to my datasets`}
                          onClick={() => {
                            start.mutate(dataset.reference);
                          }}
                        >
                          Import
                        </Button>
                      ) : (
                        <span className="text-xs text-muted">Too large for your storage</span>
                      ),
                  },
                ]}
              />
              </div>
            )
          }
        </QueryStatus>
      )}
    </div>
  );
}

function Connect() {
  const [username, setUsername] = useState('');
  const [key, setKey] = useState('');
  const [pasted, setPasted] = useState('');
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const connect = useMutation({
    mutationFn: () => {
      const file = readKaggleJson(pasted);
      return file === null ? connectKaggle(username, key) : connectKaggle(file.username, file.key);
    },
    onSuccess: async () => {
      setKey('');
      setPasted('');
      show('Kaggle is connected. Your API key is kept locked and is never shown again.', 'ok');
      await queryClient.invalidateQueries({ queryKey: kaggleKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    connect.mutate();
  };
  return (
    <form className="flex flex-col gap-5 text-sm" onSubmit={submit}>
      <p className="max-w-[70ch] text-muted">
        Connect your own Kaggle account to import Kaggle datasets and to run notebooks on your own free Kaggle GPU. On
        kaggle.com, open Settings, then API, then Create New Token. Kaggle downloads a kaggle.json file.
      </p>
      <Field label="Paste kaggle.json" hint="Paste the whole file, or fill in the two boxes below.">
        {(control) => (
          <TextArea
            {...control}
            value={pasted}
            onChange={(event) => {
              setPasted(event.target.value);
            }}
          />
        )}
      </Field>
      {readKaggleJson(pasted) === null ? (
        <div className="grid gap-x-8 gap-y-5 sm:grid-cols-2">
          <Field label="Kaggle username">
            {(control) => (
              <TextInput
                {...control}
                autoComplete="off"
                value={username}
                onChange={(event) => {
                  setUsername(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="API key">
            {(control) => (
              <TextInput
                {...control}
                type="password"
                autoComplete="off"
                value={key}
                onChange={(event) => {
                  setKey(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
      ) : null}
      <div className="flex justify-end">
        <Button type="submit" variant="primary" disabled={connect.isPending}>
          Connect Kaggle
        </Button>
      </div>
    </form>
  );
}

export function KagglePanel() {
  const rights = useRights();
  const status = useQuery({ ...accountQuery, enabled: rights.everywhere('kaggle.use') });
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const disconnect = useMutation({
    mutationFn: disconnectKaggle,
    onSuccess: async () => {
      show('Kaggle is disconnected. The studio no longer keeps your API key.', 'ok');
      await queryClient.invalidateQueries({ queryKey: accountKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  if (!rights.everywhere('kaggle.use')) {
    return null;
  }
  if (status.error instanceof StudioApiError && status.error.status === 404) {
    return (
      <Panel title="Import from Kaggle">
        <p className="text-sm text-muted">
          Kaggle is not switched on in this studio. Ask the AI Lab administrators if you need to import datasets from
          Kaggle.
        </p>
      </Panel>
    );
  }
  return (
    <Panel
      title="Import from Kaggle"
      actions={
        status.data?.state === 'connected' ? (
          <Button
            disabled={disconnect.isPending}
            onClick={() => {
              disconnect.mutate();
            }}
          >
            Disconnect Kaggle
          </Button>
        ) : null
      }
    >
      <QueryStatus query={status} loading="Checking Kaggle" failure="Kaggle could not be checked">
        {(account) =>
          account.state === 'not_connected' ? (
            <details className="text-sm">
              <summary className="cursor-pointer font-medium text-action">Connect your Kaggle account</summary>
              <div className="mt-4">
                <Connect />
              </div>
            </details>
          ) : (
            <div className="flex flex-col gap-6">
              <p className="text-sm text-muted">
                Connected as {account.username ?? 'your Kaggle account'}. Imports count towards your storage and start
                as private datasets. Check each dataset&apos;s licence on Kaggle before you share it.
              </p>
              {account.import_on ? (
                <Search />
              ) : (
                <p className="text-sm text-muted">Your administrator has turned off Kaggle import.</p>
              )}
              <Imports />
            </div>
          )
        }
      </QueryStatus>
    </Panel>
  );
}
