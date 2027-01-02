import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { readText } from '../../ui/readText';
import { FileInput } from './FileInput';
import { BundleRefused, saveLibraryLab, type LibraryLabVersion, type LibraryManifest } from './libraryApi';

type TextKey =
  'title' | 'objective' | 'expected_output' | 'course_mapping' | 'program' | 'domain' | 'modality' | 'level' | 'time';

const textFields: readonly { key: TextKey; label: string; long?: boolean }[] = [
  { key: 'title', label: 'Title' },
  { key: 'program', label: 'Program' },
  { key: 'domain', label: 'Domain' },
  { key: 'modality', label: 'Modality' },
  { key: 'level', label: 'Level' },
  { key: 'time', label: 'Time' },
  { key: 'objective', label: 'Objective', long: true },
  { key: 'expected_output', label: 'Expected output', long: true },
  { key: 'course_mapping', label: 'How it fits the courses', long: true },
];

const fileFields = [
  {
    key: 'starter',
    label: 'Starter notebook (starter.ipynb)',
    accept: '.ipynb',
  },
  {
    key: 'solution',
    label: 'Solution notebook (solution.ipynb)',
    accept: '.ipynb',
  },
  { key: 'checks', label: 'Hidden grading checks (checks.py)', accept: '.py' },
] as const;

type FileKey = (typeof fileFields)[number]['key'];

function listed(text: string, separator: string) {
  return text
    .split(separator)
    .map((entry) => entry.trim())
    .filter((entry) => entry !== '');
}

function Failure({ error }: { error: Error }) {
  return (
    <div role="alert" className="flex flex-col gap-2 rounded-box bg-err-bg p-5 text-sm text-text">
      <p className="font-medium text-err">{error.message}</p>
      {error instanceof BundleRefused ? (
        <ul className="list-disc pl-5">
          {error.problems.map((problem, index) => (
            <li key={String(index)}>{problem.message}</li>
          ))}
        </ul>
      ) : null}
    </div>
  );
}

interface EditorProps {
  lab: LibraryLabVersion;
  onClose: () => void;
  onSaved: (version: number) => void;
}

export function LibraryLabEditor({ lab, onClose, onSaved }: EditorProps) {
  const [manifest, setManifest] = useState<LibraryManifest>(lab.manifest);
  const [steps, setSteps] = useState(lab.manifest.steps.join('\n'));
  const [courses, setCourses] = useState(lab.manifest.courses.join(', '));
  const [chosen, setChosen] = useState<Partial<Record<FileKey, File>>>({});
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const save = useMutation({
    mutationFn: async () => {
      const [starter, solution, checks] = await Promise.all(
        fileFields.map(({ key }) => {
          const file = chosen[key];
          return file === undefined ? Promise.resolve(undefined) : readText(file);
        }),
      );
      return saveLibraryLab(lab.id, {
        base_version: lab.version,
        manifest: {
          ...manifest,
          steps: listed(steps, '\n'),
          courses: listed(courses, ','),
        },
        ...(starter === undefined ? {} : { starter }),
        ...(solution === undefined ? {} : { solution }),
        ...(checks === undefined ? {} : { checks }),
      });
    },
    onSuccess: async (saved) => {
      show(`Saved as version ${String(saved.version)}. Earlier versions are unchanged.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['labs', 'library'] });
      onSaved(saved.version);
    },
  });

  function submit(event: FormEvent) {
    event.preventDefault();
    save.mutate();
  }

  return (
    <Panel title={`Edit ${lab.id}`}>
      <form aria-label={`Edit ${lab.id}`} onSubmit={submit} className="flex flex-col gap-6">
        <p className="text-sm text-muted">
          Saving adds a new library version. Version {lab.version} stays as it is, labs already copied from the library
          do not change, and the History tab records who changed what.
        </p>
        <div className="grid gap-x-6 gap-y-5 sm:grid-cols-2">
          {textFields.map(({ key, label, long }) => (
            <Field key={key} label={label}>
              {(control) =>
                long === true ? (
                  <TextArea
                    {...control}
                    value={manifest[key]}
                    onChange={(event) => {
                      setManifest({ ...manifest, [key]: event.target.value });
                    }}
                  />
                ) : (
                  <TextInput
                    {...control}
                    value={manifest[key]}
                    onChange={(event) => {
                      setManifest({ ...manifest, [key]: event.target.value });
                    }}
                  />
                )
              }
            </Field>
          ))}
          <Field label="Steps" hint="One step on each line.">
            {(control) => (
              <TextArea
                {...control}
                value={steps}
                onChange={(event) => {
                  setSteps(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Courses" hint="Separate course codes with commas.">
            {(control) => (
              <TextInput
                {...control}
                value={courses}
                onChange={(event) => {
                  setCourses(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        {manifest.status === 'ready' ? (
          <section aria-label="Files" className="flex flex-col gap-3">
            <h3 className="text-base font-medium text-ink">Files</h3>
            <p className="text-sm text-muted">Choose a file only to replace it. Files you leave empty stay the same.</p>
            <div className="grid gap-3 sm:grid-cols-3">
              {fileFields.map(({ key, label, accept }) => (
                <Field key={key} label={label}>
                  {(control) => (
                    <FileInput
                      {...control}
                      accept={accept}
                      onChange={(event) => {
                        const file = event.target.files?.[0];
                        const rest = Object.fromEntries(
                          Object.entries(chosen).filter(([name]) => name !== key),
                        ) as Partial<Record<FileKey, File>>;
                        setChosen(file === undefined ? rest : { ...rest, [key]: file });
                      }}
                    />
                  )}
                </Field>
              ))}
            </div>
          </section>
        ) : null}
        {save.error === null ? null : <Failure error={save.error} />}
        <div className="flex flex-row-reverse flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={save.isPending}>
            {save.isPending ? 'Saving' : 'Save as a new version'}
          </Button>
          <Button onClick={onClose} disabled={save.isPending}>
            Cancel
          </Button>
        </div>
      </form>
    </Panel>
  );
}
