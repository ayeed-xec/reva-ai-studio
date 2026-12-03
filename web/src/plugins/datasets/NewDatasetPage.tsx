import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { useNavigate } from 'react-router';
import { PageHead } from '../../ui/PageHead';
import { useToasts } from '../../ui/toasts';
import { createDataset, datasetsKey, upload, type DatasetDetails, type Progress } from './api';
import { DetailsForm } from './DetailsForm';
import { FilePicker } from './FilePicker';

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
        subtitle="Choose the files, say what they are and who may see them. The files are checked and kept on the studio's storage."
      />
      <div className="mt-4">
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
      </div>
    </>
  );
}
