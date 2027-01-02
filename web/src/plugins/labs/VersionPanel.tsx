import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import { editManifest, filePath, removeFile, startVersion, uploadFile, type LabVersion, type Manifest } from './api';
import { formatMoment } from './labels';
import { FileInput } from './FileInput';
import { ManifestFields } from './ManifestFields';
import { starterBundle, starterFiles } from './starterFiles';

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
      show(`Saved the settings of version ${String(version.number)}.`, 'ok');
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
      <div className="flex justify-end">
        <Button
          disabled={save.isPending}
          onClick={() => {
            save.mutate();
          }}
        >
          {save.isPending ? 'Saving the settings' : 'Save settings'}
        </Button>
      </div>
    </div>
  );
}

const UNDO_MS = 10_000;

async function keptCopy(address: string, name: string): Promise<File> {
  const answer = await fetch(new URL(address, window.location.origin));
  if (!answer.ok) {
    throw new Error(`${name} could not be read, so it was not removed.`);
  }
  return new File([await answer.blob()], name);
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
  const show = useToasts((state) => state.show);
  const restore = useMutation({
    mutationFn: (file: File) => uploadFile(lab, version.number, file),
    onSuccess: (_, file) => {
      show(`Put ${file.name} back.`, 'ok');
    },
    onSettled: changed,
  });
  const remove = useMutation({
    mutationFn: async (name: string) => {
      const copy = await keptCopy(filePath(lab, version.number, name), name);
      await removeFile(lab, version.number, name);
      return copy;
    },
    onSuccess: (copy) => {
      show(`Removed ${copy.name} from version ${String(version.number)}.`, 'info', {
        lifetimeMs: UNDO_MS,
        action: {
          label: 'Undo',
          run: () => {
            restore.mutate(copy);
          },
        },
      });
    },
    onSettled: changed,
  });
  const failure = upload.error ?? remove.error ?? restore.error;

  function chosen(event: ChangeEvent<HTMLInputElement>) {
    upload.mutate([...(event.target.files ?? [])]);
    event.target.value = '';
  }

  return (
    <section aria-label="Lab files" className="flex flex-col gap-4">
      <h3 className="text-base font-medium text-ink">Files</h3>
      <ul aria-label={`Lab files of version ${String(version.number)}`} className="flex flex-col divide-y divide-line">
        {version.files.length === 0 ? (
          <li className="flex flex-col gap-2 text-sm text-muted">
            <span>No files yet. A lab needs notebook.ipynb (the task) and checks.py (how it is marked).</span>
            {editable ? (
              <span className="flex flex-wrap items-center gap-x-4 gap-y-2">
                <Button
                  size="sm"
                  busy={upload.isPending}
                  onClick={() => {
                    upload.mutate(starterBundle());
                  }}
                >
                  Add starter files
                </Button>
                {starterFiles.map((file) => (
                  <a key={file.name} href={file.href} download={file.name} className="font-medium text-action">
                    {file.label}
                  </a>
                ))}
              </span>
            ) : null}
          </li>
        ) : (
          version.files.map((name) => (
            <li key={name} className="flex items-center justify-between gap-3 py-2">
              <a href={filePath(lab, version.number, name)} download={name} className="min-w-0 truncate font-mono text-sm text-ink hover:text-action">
                {name}
              </a>
              {editable ? (
                <Button
                  size="sm"
                  aria-label={`Remove ${name}`}
                  disabled={remove.isPending || restore.isPending}
                  onClick={() => {
                    remove.mutate(name);
                  }}
                >
                  Remove
                </Button>
              ) : null}
            </li>
          ))
        )}
      </ul>
      {editable ? (
        <Field label="Add files" hint="Choose notebook.ipynb, checks.py and any data files, up to 25 MB each.">
          {(control) => <FileInput {...control} multiple disabled={upload.isPending} onChange={chosen} />}
        </Field>
      ) : null}
      {failure === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure.message}
        </p>
      )}
    </section>
  );
}

function StartVersion({ lab, version, canEdit }: VersionProps & { canEdit: boolean }) {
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
    <div className="flex flex-wrap items-center justify-between gap-x-8 gap-y-3 rounded-box bg-side px-5 py-4">
      <p className="max-w-[60ch] text-sm text-text">
        Version {version.number} is published and cannot change. Start a new version to make changes; students keep
        the version they were given.
      </p>
      {start.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {start.error.message}
        </p>
      )}
      {canEdit ? (
        <div>
          <Button
            disabled={start.isPending}
            onClick={() => {
              start.mutate();
            }}
          >
            Start version {version.number + 1}
          </Button>
        </div>
      ) : null}
    </div>
  );
}

export function VersionPanel({ lab, version, canEdit }: VersionProps & { canEdit: boolean }) {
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
      <div className="flex flex-col gap-8">
        {published === null && canEdit ? (
          <ManifestEditor key={version.number} lab={lab} version={version} />
        ) : (
          <>
            {published === null ? (
              <p className="text-sm text-muted">The lead of this lab is still preparing this version.</p>
            ) : (
              <StartVersion lab={lab} version={version} canEdit={canEdit} />
            )}
            <ManifestFields value={version.manifest} />
          </>
        )}
        <BundleFiles lab={lab} version={version} editable={published === null && canEdit} />
      </div>
    </Panel>
  );
}
