import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { answerOf, studioApi } from '../../../api/client';
import { Button } from '../../../ui/Button';
import { Field, TextInput } from '../../../ui/Field';
import { Meter } from '../../../ui/Meter';
import { Pill } from '../../../ui/Pill';
import { ChangePanel } from '../actions/ChangePanel';
import { gigabytes, uploadsQuery, type ClusterAction, type ClusterUpload } from '../api';
import { ModelCheckSummary } from './ModelCheck';
import { pickedFolder, sameFiles, sendFiles, startUpload, type PickedFolder, type Sent } from './uploading';

const copyWords = {
  waiting: { label: 'Waiting for the helper', tone: 'info' },
  sending: { label: 'Copying', tone: 'info' },
  done: { label: 'Copied', tone: 'ok' },
  failed: { label: 'Failed', tone: 'err' },
} as const;

async function resumeOrStart(folder: string, picked: PickedFolder): Promise<ClusterUpload> {
  const list = await answerOf(studioApi.GET('/api/clusterops/models/uploads'));
  const earlier = list.uploads.find((upload) => !upload.complete && sameFiles(upload, picked, folder));
  return earlier ?? startUpload(folder, picked);
}

function FolderPicker({ onPicked }: { onPicked: (picked: PickedFolder) => void }) {
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => {
    input.current?.setAttribute('webkitdirectory', '');
  }, []);
  return (
    <Field
      label="Model folder"
      hint="Pick the folder that holds config.json, the tokenizer and the weights. Hidden files are left out."
    >
      {(control) => (
        <input
          {...control}
          ref={input}
          type="file"
          multiple
          className="w-full rounded-box bg-side px-4 py-2.5 text-sm text-text"
          onChange={(event) => {
            onPicked(pickedFolder(Array.from(event.target.files ?? [])));
          }}
        />
      )}
    </Field>
  );
}

export function UploadSource({
  tier,
  gpuGib,
  onReady,
}: {
  tier: string;
  gpuGib: number;
  onReady: (folder: string) => void;
}) {
  const queryClient = useQueryClient();
  const uploads = useQuery(uploadsQuery);
  const [picked, setPicked] = useState<PickedFolder | null>(null);
  const [folder, setFolder] = useState('');
  const [sent, setSent] = useState<Sent | null>(null);
  const [uploadId, setUploadId] = useState<string | null>(null);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const stopped = useRef(false);
  useEffect(() => {
    stopped.current = false;
    return () => {
      stopped.current = true;
    };
  }, []);
  const send = useMutation({
    mutationFn: async () => {
      if (picked === null) {
        return;
      }
      const upload = await resumeOrStart(folder.trim(), picked);
      setUploadId(upload.id);
      await sendFiles(upload, picked, setSent, () => stopped.current);
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: uploadsQuery.queryKey }),
  });
  const upload = uploads.data?.uploads.find((each) => each.id === uploadId);

  if (uploads.data?.enabled === false) {
    return (
      <p role="note" className="text-sm text-text">
        Uploading is not set up on this studio. Ask IT to set an upload folder in the server configuration file and restart the
        studio, or download the model from Hugging Face.
      </p>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <form
        aria-label="Upload a model from this computer"
        className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2"
        onSubmit={(event) => {
          event.preventDefault();
          send.mutate();
        }}
      >
        <FolderPicker
          onPicked={(chosen) => {
            setPicked(chosen);
            setFolder(chosen.folder);
            setUploadId(null);
            setSent(null);
          }}
        />
        <Field label="Folder name on the servers" hint="Letters, digits, dots, dashes and underscores.">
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
        {picked === null ? null : (
          <p className="text-sm text-muted md:col-span-2">
            {`${String(picked.files.length)} files, ${gigabytes(picked.files.reduce((total, each) => total + each.file.size, 0))}. If the upload stops, pick the same folder again and it carries on where it stopped.`}
          </p>
        )}
        <div className="flex justify-end md:col-span-2">
          <Button type="submit" variant="primary" disabled={picked === null || send.isPending}>
            {send.isPending ? 'Uploading' : 'Upload'}
          </Button>
        </div>
      </form>
      {sent === null ? null : (
        <div className="flex flex-col gap-1 text-sm text-text">
          <Meter label="Upload progress" value={sent.sent} max={Math.max(sent.total, 1)} />
          <p>
            {sent.sent >= sent.total
              ? `All ${gigabytes(sent.total)} arrived.`
              : `${gigabytes(sent.sent)} of ${gigabytes(sent.total)} sent, now ${sent.file}.`}
          </p>
        </div>
      )}
      {send.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {send.error.message}
        </p>
      )}
      {upload?.check === null || upload?.check === undefined ? null : (
        <ModelCheckSummary check={upload.check} gpuGib={gpuGib} />
      )}
      {upload?.check?.ready === true && upload.copies.length === 0 && change === null ? (
        <div>
          <Button
            variant="primary"
            onClick={() => {
              setChange({
                kind: 'copy_uploaded_model',
                upload: upload.id,
                tier,
              });
            }}
          >
            {`Review copy to the ${tier} tier`}
          </Button>
        </div>
      ) : null}
      {change === null ? null : (
        <ChangePanel
          action={change}
          onClose={() => {
            setChange(null);
          }}
        />
      )}
      {upload === undefined || upload.copies.length === 0 ? null : (
        <ul aria-label="Copies to the servers" className="flex flex-col gap-1 text-sm text-text">
          {upload.copies.map((copy) => (
            <li key={copy.server} className="flex flex-wrap items-center gap-2">
              <Pill tone={copyWords[copy.state].tone}>{copyWords[copy.state].label}</Pill>
              {`${copy.server}: ${gigabytes(copy.sent_bytes)} of ${gigabytes(upload.total_bytes)}`}
              {copy.note === '' ? null : <span className="text-muted">{copy.note}</span>}
            </li>
          ))}
        </ul>
      )}
      {upload?.check?.ready === true ? (
        <div>
          <Button
            variant={
              upload.copies.length > 0 && upload.copies.every((copy) => copy.state === 'done') ? 'primary' : 'secondary'
            }
            onClick={() => {
              onReady(upload.folder);
            }}
          >
            Next: check the files on the servers
          </Button>
        </div>
      ) : null}
    </div>
  );
}
