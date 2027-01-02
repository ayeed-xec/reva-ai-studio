import { useQuery } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { Link, useSearchParams } from 'react-router';
import { DatasetsPanels } from '../../shell/Panels';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { datasetsQuery, kindLabels, size, type Dataset } from './api';
import { OneDrivePanel } from './OneDrivePanel';
import { StoragePanel } from './StoragePanel';
import { useAudience } from '../../shell/audience';

const connectNotes: Record<string, { tone: 'ok' | 'err'; text: string }> = {
  connected: { tone: 'ok', text: 'OneDrive is connected. Choose a file or folder below to copy it into your datasets.' },
  refused: { tone: 'err', text: 'Microsoft did not give the studio access to your OneDrive, so nothing was connected.' },
  expired: { tone: 'err', text: 'The OneDrive connection took too long. Press Connect OneDrive and try again.' },
  failed: { tone: 'err', text: 'OneDrive could not be connected. Try again in a few minutes.' },
};

function ConnectNote() {
  const [search] = useSearchParams();
  const note = connectNotes[search.get('onedrive') ?? ''];
  if (note === undefined) {
    return null;
  }
  return (
    <p
      role={note.tone === 'err' ? 'alert' : 'status'}
      className={`rounded-box px-4 py-3 text-sm ${note.tone === 'ok' ? 'bg-ok-bg text-ok' : 'bg-err-bg text-err'}`}
    >
      {note.text}
    </p>
  );
}

function DatasetTable({ caption, datasets }: { caption: string; datasets: readonly Dataset[] }) {
  return (
    <Table
      caption={caption}
      rows={datasets}
      rowKey={(dataset) => dataset.id}
      columns={[
        {
          header: 'Dataset',
          cell: (dataset: Dataset) => (
            <div className="flex min-w-0 flex-col gap-0.5">
              <Link to={`/datasets/${dataset.id}`} className="font-medium text-ink no-underline hover:text-action">
                {dataset.name}
              </Link>
              {dataset.description === '' ? null : (
                <span className="line-clamp-2 text-xs text-muted">{dataset.description}</span>
              )}
            </div>
          ),
        },
        { header: 'Who sees it', cell: (dataset: Dataset) => kindLabels[dataset.kind] },
        { header: 'Added by', cell: (dataset: Dataset) => dataset.owner },
        {
          header: 'Size',
          cell: (dataset: Dataset) => (
            <div className="flex flex-col gap-0.5 whitespace-nowrap">
              <span>{size(dataset.bytes)}</span>
              {dataset.version === null ? null : (
                <span className="text-xs text-muted">{`Version ${String(dataset.version)}`}</span>
              )}
            </div>
          ),
        },
        {
          header: 'My notebook',
          cell: (dataset: Dataset) =>
            dataset.hidden ? <Pill tone="warn">Hidden</Pill> : dataset.in_notebook ? <Pill tone="ok">Added</Pill> : <span className="text-muted">Not added</span>,
        },
      ]}
    />
  );
}

function Shelf({ datasets, empty, action }: { datasets: readonly Dataset[]; empty: string; action?: ReactNode }) {
  if (datasets.length === 0) {
    return <EmptyState title="Nothing here yet" detail={empty} action={action} />;
  }
  return <DatasetTable caption="Datasets" datasets={datasets} />;
}

export default function DatasetsPage() {
  const audience = useAudience();
  const list = useQuery(datasetsQuery);
  return (
    <>
      <PageHead
        title="Datasets"
        subtitle="Data for your notebooks, fine-tuning and training jobs."
        actions={
          <ButtonLink to="/datasets/new" variant="primary">
            Add a dataset
          </ButtonLink>
        }
      />
      <div className="flex flex-col gap-8">
        <ConnectNote />
        <QueryStatus query={list} loading="Loading the datasets" failure="The datasets could not be loaded">
          {({ datasets, storage }) => (
            <div className="flex flex-col gap-8">
              <Tabs
                label="Datasets"
                tabs={[
                  {
                    id: 'reva',
                    label: 'AI Lab library',
                    panel: (
                      <Shelf
                        datasets={datasets.filter((dataset) => dataset.kind === 'reva')}
                        empty={
                          audience === 'student'
                            ? 'Datasets your faculty and the AI Lab share appear here.'
                            : 'Datasets that staff and the AI Lab share with everyone at REVA appear here.'
                        }
                      />
                    ),
                  },
                  {
                    id: 'mine',
                    label: 'Mine',
                    panel: (
                      <Shelf
                        datasets={datasets.filter((dataset) => dataset.you.mine && dataset.kind !== 'reva')}
                        empty="Datasets you add, copy from OneDrive or import from Kaggle appear here. They are private until you share them."
                        action={<ButtonLink to="/datasets/new">Add a dataset</ButtonLink>}
                      />
                    ),
                  },
                  {
                    id: 'others',
                    label: 'Shared by others',
                    panel: (
                      <Shelf
                        datasets={datasets.filter((dataset) => !dataset.you.mine && dataset.kind === 'shared')}
                        empty="Datasets other people share with everyone in the studio appear here."
                      />
                    ),
                  },
                ]}
              />
              <StoragePanel storage={storage} />
            </div>
          )}
        </QueryStatus>
        <OneDrivePanel />
        <DatasetsPanels />
      </div>
    </>
  );
}
