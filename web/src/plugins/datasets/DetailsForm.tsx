import { useQuery } from '@tanstack/react-query';
import { useId, useState, type FormEvent, type ReactNode } from 'react';
import { useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { batchesQuery, type DatasetDetails, type DatasetKind } from './api';

interface DetailsFormProps {
  label: string;
  initial: DatasetDetails;
  submitLabel: string;
  busyLabel: string;
  busy: boolean;
  failure: string | undefined;
  ready?: boolean;
  children?: ReactNode;
  onSubmit: (details: DatasetDetails) => void;
}

interface Choice {
  kind: DatasetKind;
  label: string;
  hint: string;
}

const choices: readonly Choice[] = [
  { kind: 'private', label: 'Private (only me)', hint: 'Nobody else sees it.' },
  {
    kind: 'shared',
    label: 'Shared with everyone at REVA',
    hint: 'Anyone at REVA who signs in to the studio can see and use it.',
  },
  {
    kind: 'reva',
    label: 'AI Lab library',
    hint: 'Listed with the AI Lab datasets, for everyone or for the batches you choose. Only staff can add to it.',
  },
];

function BatchPicker({ chosen, onChange }: { chosen: readonly string[]; onChange: (ids: string[]) => void }) {
  const rights = useRights();
  const batches = useQuery(batchesQuery(rights.everywhere('people.manage_cohorts')));
  if (batches.data === undefined || batches.data.length === 0) {
    return null;
  }
  return (
    <fieldset className="flex flex-col gap-1 rounded-box border border-line px-3 py-2">
      <legend className="text-xs font-semibold text-ink">Only for these batches</legend>
      <p className="text-xs text-muted">Choose none to show it to everyone who signs in.</p>
      {batches.data.map((batch) => (
        <label key={batch.id} className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={chosen.includes(batch.id)}
            onChange={(event) => {
              onChange(event.target.checked ? [...chosen, batch.id] : chosen.filter((id) => id !== batch.id));
            }}
          />
          {batch.name}
        </label>
      ))}
    </fieldset>
  );
}

export function DetailsForm({
  label,
  initial,
  submitLabel,
  busyLabel,
  busy,
  failure,
  ready = true,
  children,
  onSubmit,
}: DetailsFormProps) {
  const rights = useRights();
  const baseId = useId();
  const [name, setName] = useState(initial.name);
  const [description, setDescription] = useState(initial.description ?? '');
  const [source, setSource] = useState(initial.source ?? '');
  const [licence, setLicence] = useState(initial.licence ?? '');
  const [kind, setKind] = useState<DatasetKind>(initial.kind);
  const [personal, setPersonal] = useState(initial.personal_data ?? false);
  const [batches, setBatches] = useState<string[]>(initial.batch_ids ?? []);
  const canPublish = rights.everywhere('datasets.publish');
  const offered = choices.filter((choice) => choice.kind !== 'reva' || canPublish || initial.kind === 'reva');
  const sharing = kind !== 'private';

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmit({
      name: name.trim(),
      description: description.trim(),
      source: source.trim(),
      licence: licence.trim() === '' ? null : licence.trim(),
      kind,
      personal_data: personal,
      batch_ids: kind === 'reva' ? batches : [],
    });
  }

  return (
    <form aria-label={label} onSubmit={submit} className="flex max-w-xl flex-col gap-4">
      {children}
      <Field label="Name" hint="A short name people will recognise, such as Kannada movie reviews.">
        {(control) => (
          <TextInput
            {...control}
            required
            maxLength={120}
            value={name}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="What is in it" hint="What each file or row holds, so others know if it suits them.">
        {(control) => (
          <TextArea
            {...control}
            maxLength={2000}
            value={description}
            onChange={(event) => {
              setDescription(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="Where it comes from" hint="A link or a short note, such as Collected in the 2026 survey.">
        {(control) => (
          <TextInput
            {...control}
            maxLength={500}
            value={source}
            onChange={(event) => {
              setSource(event.target.value);
            }}
          />
        )}
      </Field>
      <Field
        label="Licence"
        hint={sharing ? 'Needed before you share it, such as CC BY 4.0 or Internal use only.' : 'Needed only if you share it later.'}
      >
        {(control) => (
          <TextInput
            {...control}
            required={sharing}
            maxLength={200}
            value={licence}
            onChange={(event) => {
              setLicence(event.target.value);
            }}
          />
        )}
      </Field>
      <div className="flex items-start gap-2 text-sm">
        <input
          id={`${baseId}-personal`}
          type="checkbox"
          className="mt-1"
          aria-describedby={`${baseId}-personal-hint`}
          checked={personal}
          onChange={(event) => {
            setPersonal(event.target.checked);
            if (event.target.checked) {
              setKind('private');
            }
          }}
        />
        <div>
          <label htmlFor={`${baseId}-personal`} className="font-medium text-ink">
            Contains personal data
          </label>
          <p id={`${baseId}-personal-hint`} className="text-xs text-muted">
            Names, phone numbers, photos of people, marks or anything else that identifies someone. A dataset with
            personal data stays private to you.
          </p>
        </div>
      </div>
      <fieldset className="flex flex-col gap-2">
        <legend className="text-xs font-semibold text-ink">Who can see it</legend>
        {offered.map((choice) => (
          <div key={choice.kind} className="flex items-start gap-2 text-sm">
            <input
              id={`${baseId}-${choice.kind}`}
              type="radio"
              name="kind"
              className="mt-1"
              aria-describedby={`${baseId}-${choice.kind}-hint`}
              value={choice.kind}
              checked={kind === choice.kind}
              disabled={personal && choice.kind !== 'private'}
              onChange={() => {
                setKind(choice.kind);
              }}
            />
            <div>
              <label htmlFor={`${baseId}-${choice.kind}`} className="font-medium text-ink">
                {choice.label}
              </label>
              <p id={`${baseId}-${choice.kind}-hint`} className="text-xs text-muted">
                {choice.hint}
              </p>
            </div>
          </div>
        ))}
        {personal ? <p className="text-xs text-muted">Sharing is off because the dataset contains personal data.</p> : null}
      </fieldset>
      {kind === 'reva' ? <BatchPicker chosen={batches} onChange={setBatches} /> : null}
      {failure === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure}
        </p>
      )}
      <div>
        <Button type="submit" variant="primary" disabled={busy || !ready}>
          {busy ? busyLabel : submitLabel}
        </Button>
      </div>
    </form>
  );
}
