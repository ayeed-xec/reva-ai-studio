import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate } from 'react-router';
import { DatasetsPanels } from '../../shell/Panels';
import { useRights } from '../../shell/useRights';
import { PageHead } from '../../ui/PageHead';
import { useToasts } from '../../ui/toasts';
import { createDataset, datasetsKey, upload, type DatasetDetails, type Progress } from './api';
import { DetailsForm } from './DetailsForm';
import { FilePicker } from './FilePicker';
import { OneDrivePanel } from './OneDrivePanel';
import { useWorkspace } from '../../shell/workspace';

type Source = 'computer' | 'onedrive' | 'kaggle';

const sourceLabels: Record<Source, string> = {
  computer: 'Files from this computer',
  onedrive: 'OneDrive',
  kaggle: 'Kaggle',
};

function SourcePicker({
  source,
  offered,
  onChange,
}: {
  source: Source;
  offered: readonly Source[];
  onChange: (source: Source) => void;
}) {
  return (
    <fieldset className="flex flex-wrap gap-4 text-sm">
      <legend className="mb-2 text-xs font-semibold text-ink">Where are the files?</legend>
      {offered.map((choice) => (
        <label key={choice} className="flex items-center gap-2">
          <input
            type="radio"
            name="source"
            value={choice}
            checked={source === choice}
            onChange={() => {
              onChange(choice);
            }}
          />
          {sourceLabels[choice]}
        </label>
      ))}
    </fieldset>
  );
}

const blank: DatasetDetails = {
  name: '',
  description: '',
  source: '',
  licence: null,
  kind: 'private',
  personal_data: false,
  batch_ids: [],
};

export default function NewDatasetPage() {
  const [files, setFiles] = useState<File[]>([]);
  const [source, setSource] = useState<Source>('computer');
  const rights = useRights();
  const researcherPhase = !useWorkspace().off.has('researcher');
  const offered: Source[] = !researcherPhase
    ? ['computer']
    : rights.everywhere('kaggle.use')
      ? ['computer', 'onedrive', 'kaggle']
      : ['computer', 'onedrive'];
  const [progress, setProgress] = useState<Progress | null>(null);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const add = useMutation({
    mutationFn: async (details: DatasetDetails) => createDataset(await upload(files, setProgress), details),
    onSuccess: async (created, details) => {
      show(`${details.name} is saved as version 1.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: datasetsKey });
      await navigate(`/datasets/${created.id}`);
    },
    onSettled: () => {
      setProgress(null);
    },
  });

  return (
    <>
      <PageHead
        title="Add a dataset"
        subtitle="Choose where the files come from, say what they are and who may see them. The files are checked and kept on the studio's storage."
      />
      <div className="mt-4 flex flex-col gap-4">
        <SourcePicker source={source} offered={offered} onChange={setSource} />
        {source === 'onedrive' ? <OneDrivePanel /> : null}
        {source === 'kaggle' ? <DatasetsPanels /> : null}
        {source === 'computer' ? (
          <DetailsForm
            label="Add a dataset"
            initial={blank}
            submitLabel="Save the dataset"
            busyLabel={
              progress === null || progress.sent >= progress.total
                ? 'Saving the dataset'
                : `Sending file ${String(progress.sent + 1)} of ${String(progress.total)}`
            }
            busy={add.isPending}
            ready={files.length > 0}
            failure={add.error?.message}
            onSubmit={(details) => {
              add.mutate(details);
            }}
          >
            <FilePicker files={files} onChange={setFiles} />
          </DetailsForm>
        ) : null}
      </div>
    </>
  );
}
