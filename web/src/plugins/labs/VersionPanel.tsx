import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import { editManifest, filePath, removeFile, startVersion, uploadFile, type LabVersion, type Manifest } from './api';
import { formatMoment } from './labels';
import { ManifestFields } from './ManifestFields';

interface VersionProps {
  lab: string;
  version: LabVersion;
}

function useLabChanged() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ['labs'] });
}

function ManifestEditor({ lab, version }: VersionProps) {
  const changed = useLabChanged();
  const show = useToasts((state) => state.show);
  const [manifest, setManifest] = useState<Manifest>(version.manifest);
  const save = useMutation({
    mutationFn: () => editManifest(lab, version.number, manifest),
    onSuccess: async () => {
      show(`Saved the manifest of version ${String(version.number)}.`, 'ok');
      await changed();
    },
  });
  return (
    <div className="flex flex-col gap-3">
      <ManifestFields value={manifest} onChange={setManifest} />
      {save.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {save.error.message}
        </p>
      )}
      <div>
        <Button
          disabled={save.isPending}
          onClick={() => {
            save.mutate();
          }}
        >
          {save.isPending ? 'Saving the manifest' : 'Save manifest'}
        </Button>
      </div>
    </div>
  );
}

function BundleFiles({ lab, version, editable }: VersionProps & { editable: boolean }) {
  const changed = useLabChanged();
  const upload = useMutation({
    mutationFn: async (files: readonly File[]) => {
      for (const file of files) {
        await uploadFile(lab, version.number, file);
      }
    },
    onSettled: changed,
  });
  const remove = useMutation({
    mutationFn: (name: string) => removeFile(lab, version.number, name),
    onSettled: changed,
  });
  const failure = upload.error ?? remove.error;

  function chosen(event: ChangeEvent<HTMLInputElement>) {
    upload.mutate([...(event.target.files ?? [])]);
    event.target.value = '';
  }

  return (
    <div className="flex flex-col gap-3">
      <ul aria-label={`Bundle of version ${String(version.number)}`} className="rounded-box border border-line">
        {version.files.length === 0 ? (
          <li className="px-3.5 py-2.5 text-sm text-muted">No files yet. A lab needs notebook.ipynb and checks.py.</li>
        ) : (
          version.files.map((name) => (
            <li key={name} className="flex items-center justify-between gap-3 border-b border-line px-3.5 py-2 last:border-b-0">
              <a href={filePath(lab, version.number, name)} download={name} className="font-mono text-sm text-action">
                {name}
              </a>
              {editable ? (
                <Button
                  disabled={remove.isPending}
                  onClick={() => {
                    remove.mutate(name);
                  }}
                >
                  Remove {name}
                </Button>
              ) : null}
            </li>
          ))
        )}
      </ul>
      {editable ? (
        <Field label="Add files" hint="Upload notebook.ipynb, checks.py and any data files, up to 25 MB each.">
          {(control) => <TextInput {...control} type="file" multiple disabled={upload.isPending} onChange={chosen} />}
        </Field>
      ) : null}
      {failure === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure.message}
        </p>
      )}
    </div>
  );
}

function StartVersion({ lab, version }: VersionProps) {
  const changed = useLabChanged();
  const show = useToasts((state) => state.show);
  const start = useMutation({
    mutationFn: () => startVersion(lab),
    onSuccess: async ({ number }) => {
      show(`Started version ${String(number)} as an editable copy of version ${String(version.number)}.`, 'ok');
      await changed();
    },
  });
  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm text-text">
        Version {version.number} is published and cannot change. Start a new version to make changes; students keep
        the version they were given.
      </p>
      {start.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {start.error.message}
        </p>
      )}
      <div>
        <Button
          variant="primary"
          disabled={start.isPending}
          onClick={() => {
            start.mutate();
          }}
        >
          Start version {version.number + 1}
        </Button>
      </div>
    </div>
  );
}

export function VersionPanel({ lab, version }: VersionProps) {
  const published = version.published_at;
  return (
    <Panel
      title={`Version ${String(version.number)}`}
      actions={
        published === null ? (
          <Pill tone="info">Draft</Pill>
        ) : (
          <Pill tone="ok">{`Published ${formatMoment(published)}`}</Pill>
        )
      }
    >
      <div className="flex flex-col gap-4">
        {published === null ? (
          <ManifestEditor key={version.number} lab={lab} version={version} />
        ) : (
          <>
            <ManifestFields value={version.manifest} />
            <StartVersion lab={lab} version={version} />
          </>
        )}
        <BundleFiles lab={lab} version={version} editable={published === null} />
      </div>
    </Panel>
  );
}
