import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { FileInput } from './FileInput';
import type { LabDetail, LabVersion } from './api';
import {
  addExperiment,
  aiHelpLabels,
  copyLab,
  correctLab,
  decideDraft,
  describeChange,
  deviceLabels,
  draftExperiment,
  editExperiment,
  experimentsQuery,
  removeExperiment,
  reviewDraft,
  timetablePath,
  uploadPrivate,
  type LabAiHelp,
  type LabChangeNotice,
  type LabDevice,
  type LabExperiment,
  type LabExperimentFields,
  type LabExperimentList,
} from './experimentsApi';

const blank: LabExperimentFields = {
  title: '',
  aim: '',
  instructions: '',
  required_names: [],
  device: 'cpu',
  minutes: 30,
  dataset_id: null,
  marks: 10,
  ai_help: 'full',
};

function fieldsOf(experiment: LabExperiment): LabExperimentFields {
  return {
    title: experiment.title,
    aim: experiment.aim,
    instructions: experiment.instructions,
    required_names: experiment.required_names,
    device: experiment.device,
    minutes: experiment.minutes,
    dataset_id: experiment.dataset_id,
    marks: experiment.marks,
    ai_help: experiment.ai_help,
  };
}

interface Target {
  lab: string;
  version: number;
}

function useRefresh(target: Target) {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ['labs', 'lab', target.lab] });
}

function ExperimentForm({
  target,
  editing,
  onDone,
}: {
  target: Target;
  editing: LabExperiment | null;
  onDone: () => void;
}) {
  const [fields, setFields] = useState<LabExperimentFields>(editing === null ? blank : fieldsOf(editing));
  const [names, setNames] = useState((editing?.required_names ?? []).join(', '));
  const refresh = useRefresh(target);
  const save = useMutation({
    mutationFn: () => {
      const body = {
        ...fields,
        required_names: names
          .split(',')
          .map((name) => name.trim())
          .filter((name) => name !== ''),
      };
      return editing === null
        ? addExperiment(target.lab, target.version, body)
        : editExperiment(target.lab, target.version, editing.id, body);
    },
    onSuccess: async () => {
      await refresh();
      onDone();
    },
  });
  function set<K extends keyof LabExperimentFields>(key: K, value: LabExperimentFields[K]) {
    setFields((current) => ({ ...current, [key]: value }));
  }
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }
  return (
    <form aria-label={editing === null ? 'New experiment' : `Edit ${editing.title}`} onSubmit={submit} className="flex flex-col gap-3">
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="Title">
          {(control) => (
            <TextInput
              {...control}
              required
              value={fields.title}
              onChange={(event) => {
                set('title', event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Required function and result names" hint="Separate names with commas, for example train_model, accuracy.">
          {(control) => (
            <TextInput
              {...control}
              value={names}
              onChange={(event) => {
                setNames(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Aim">
          {(control) => (
            <TextArea
              {...control}
              value={fields.aim ?? ''}
              onChange={(event) => {
                set('aim', event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Instructions or pseudocode">
          {(control) => (
            <TextArea
              {...control}
              value={fields.instructions ?? ''}
              onChange={(event) => {
                set('instructions', event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Runs on">
          {(control) => (
            <Select
              {...control}
              value={fields.device}
              onChange={(event) => {
                set('device', event.target.value as LabDevice);
              }}
              options={[
                { value: 'cpu', label: deviceLabels.cpu },
                { value: 'gpu', label: deviceLabels.gpu },
              ]}
            />
          )}
        </Field>
        <Field label="Minutes">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              max={600}
              required
              value={String(fields.minutes)}
              onChange={(event) => {
                set('minutes', Number(event.target.value));
              }}
            />
          )}
        </Field>
        <Field label="Dataset" hint="A dataset id from the studio or the lab library; leave empty for none.">
          {(control) => (
            <TextInput
              {...control}
              value={fields.dataset_id ?? ''}
              onChange={(event) => {
                set('dataset_id', event.target.value === '' ? null : event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Marks">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={0}
              value={String(fields.marks ?? 0)}
              onChange={(event) => {
                set('marks', Number(event.target.value));
              }}
            />
          )}
        </Field>
        <Field label="AI help">
          {(control) => (
            <Select
              {...control}
              value={fields.ai_help ?? 'full'}
              onChange={(event) => {
                set('ai_help', event.target.value as LabAiHelp);
              }}
              options={(Object.keys(aiHelpLabels) as LabAiHelp[]).map((value) => ({ value, label: aiHelpLabels[value] }))}
            />
          )}
        </Field>
      </div>
      {save.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {save.error.message}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={save.isPending}>
          {editing === null ? 'Add experiment' : 'Save experiment'}
        </Button>
        <Button onClick={onDone}>Cancel</Button>
      </div>
    </form>
  );
}

function DraftReview({ target, experiment }: { target: Target; experiment: LabExperiment }) {
  const draft = useQuery({
    queryKey: ['labs', 'lab', target.lab, 'draft', experiment.id],
    queryFn: () => reviewDraft(target.lab, target.version, experiment.id),
  });
  const refresh = useRefresh(target);
  const decide = useMutation({
    mutationFn: (accept: boolean) => decideDraft(target.lab, target.version, experiment.id, accept),
    onSuccess: refresh,
  });
  return (
    <section aria-label={`AI draft for ${experiment.title}`} className="flex flex-col gap-2 rounded-box bg-side p-4">
      <QueryStatus query={draft} loading="Loading the AI draft" failure="The AI draft could not be loaded">
        {(loaded) => (
          <>
            <p className="text-sm text-text">
              The AI drafted a solution and checks. Read them before accepting; they are private and never shown to students.
            </p>
            <h4 className="text-xs font-semibold text-ink">Solution</h4>
            <pre className="overflow-x-auto rounded-box bg-side p-2 font-mono text-xs">{loaded.solution}</pre>
            <h4 className="text-xs font-semibold text-ink">Checks</h4>
            <pre className="overflow-x-auto rounded-box bg-side p-2 font-mono text-xs">{loaded.checks}</pre>
            <div className="flex gap-2">
              <Button
                variant="primary"
                disabled={decide.isPending}
                onClick={() => {
                  decide.mutate(true);
                }}
              >
                Accept the draft
              </Button>
              <Button
                disabled={decide.isPending}
                onClick={() => {
                  decide.mutate(false);
                }}
              >
                Reject the draft
              </Button>
            </div>
          </>
        )}
      </QueryStatus>
    </section>
  );
}

function PrivateFiles({ target, experiment }: { target: Target; experiment: LabExperiment }) {
  const refresh = useRefresh(target);
  const show = useToasts((state) => state.show);
  const upload = useMutation({
    mutationFn: ({ kind, file }: { kind: 'solution' | 'checks'; file: File }) =>
      uploadPrivate(target.lab, target.version, experiment.id, kind, file),
    onSuccess: refresh,
    onError: (error) => {
      show(`The file was not saved: ${error.message}`, 'err');
    },
  });
  const draft = useMutation({
    mutationFn: () => draftExperiment(target.lab, target.version, experiment.id),
    onSuccess: refresh,
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  function chosen(kind: 'solution' | 'checks') {
    return (event: ChangeEvent<HTMLInputElement>) => {
      const file = event.target.files?.[0];
      if (file !== undefined) {
        upload.mutate({ kind, file });
      }
      event.target.value = '';
    };
  }
  return (
    <div className="flex flex-col gap-2">
      <div className="grid items-end gap-4 text-sm lg:grid-cols-[1fr_1fr_auto]">
        <label className="flex min-w-0 flex-col gap-2 text-ink">
          {`Solution for ${experiment.title}`}
          <FileInput accept=".ipynb,.py" onChange={chosen('solution')} />
        </label>
        <label className="flex min-w-0 flex-col gap-2 text-ink">
          {`Checks for ${experiment.title}`}
          <FileInput accept=".py" onChange={chosen('checks')} />
        </label>
        <Button
          disabled={draft.isPending}
          onClick={() => {
            draft.mutate();
          }}
        >
          {draft.isPending ? 'Drafting' : `Ask AI to draft ${experiment.title}`}
        </Button>
      </div>
      {experiment.has_draft ? <DraftReview target={target} experiment={experiment} /> : null}
    </div>
  );
}

function measuredText(experiment: LabExperiment) {
  if (experiment.measured === null) {
    return 'Not measured';
  }
  const memory = experiment.measured.memory_mb === null ? '' : `, ${String(experiment.measured.memory_mb)} MB GPU memory`;
  return `${String(experiment.measured.seconds)} s${memory}`;
}

function Readiness({ list }: { list: LabExperimentList }) {
  const { readiness } = list;
  return (
    <section aria-label="Before booking" className="flex flex-col gap-2">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        {readiness.trial_passed ? <Pill tone="ok">Trial passed</Pill> : <Pill tone="warn">No passing trial yet</Pill>}
        {readiness.seats === null ? null : (
          <span>{`The measured GPU memory allows ${String(readiness.seats)} students on the lab GPUs at once.`}</span>
        )}
      </p>
      {readiness.warnings.length === 0 ? null : (
        <ul role="alert" className="flex list-disc flex-col gap-1 pl-5 text-sm text-warn">
          {readiness.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
    </section>
  );
}

export function ChangeSummary({ notice }: { notice: LabChangeNotice }) {
  return (
    <section aria-label="What changed" className="flex flex-col gap-1 text-sm">
      <p className="font-semibold text-ink">{`Version ${String(notice.version)} corrects version ${String(notice.from_version)}`}</p>
      {notice.note === '' ? null : <p>{notice.note}</p>}
      <ul className="list-disc pl-5">
        {notice.changes.map((change) => (
          <li key={`${change.title}-${change.change}`}>{describeChange(change)}</li>
        ))}
      </ul>
    </section>
  );
}

function ExperimentTable({ target, list, editable }: { target: Target; list: LabExperimentList; editable: boolean }) {
  const [editing, setEditing] = useState<LabExperiment | 'new' | null>(null);
  const refresh = useRefresh(target);
  const remove = useMutation({
    mutationFn: (experiment: string) => removeExperiment(target.lab, target.version, experiment),
    onSuccess: refresh,
  });
  return (
    <div className="flex flex-col gap-3">
      {list.experiments.length === 0 ? (
        <p className="text-sm text-muted">No experiments yet. Add each experiment students will do in this lab.</p>
      ) : (
        <Table
          caption="Experiments"
          rows={list.experiments}
          rowKey={(experiment) => experiment.id}
          columns={[
            {
              header: 'Experiment',
              cell: (experiment) => (
                <div className="flex flex-col gap-0.5">
                  <span className="font-medium text-ink">{`${String(experiment.position + 1)}. ${experiment.title}`}</span>
                  <span className="flex flex-wrap gap-x-3 text-muted">
                    <span>{deviceLabels[experiment.device]}</span>
                    <span>{`${String(experiment.minutes)} minutes`}</span>
                    <span>{`${String(experiment.marks)} marks`}</span>
                  </span>
                </div>
              ),
            },
            { header: 'AI help', cell: (experiment) => aiHelpLabels[experiment.ai_help] },
            {
              header: 'Solution and checks',
              cell: (experiment) =>
                experiment.has_solution && experiment.has_checks ? (
                  <Pill tone="ok">Ready</Pill>
                ) : experiment.has_draft ? (
                  <Pill tone="info">AI draft to review</Pill>
                ) : (
                  <Pill tone="warn">Missing</Pill>
                ),
            },
            {
              header: 'Trial measurement',
              cell: (experiment) => (
                <div className="flex flex-col items-start gap-1">
                  <span>{measuredText(experiment)}</span>
                  {experiment.planning === null ? null : experiment.planning.memory_too_high ? (
                    <Pill tone="err">Memory too high</Pill>
                  ) : (
                    <span className="text-muted">{`${String(experiment.planning.seats)} seats`}</span>
                  )}
                </div>
              ),
            },
            ...(editable
              ? [
                  {
                    header: 'Change',
                    cell: (experiment: LabExperiment) => (
                      <span className="flex gap-2">
                        <Button
                          size="sm"
                          aria-label={`Edit ${experiment.title}`}
                          onClick={() => {
                            setEditing(experiment);
                          }}
                        >
                          Edit
                        </Button>
                        <Button
                          size="sm"
                          aria-label={`Remove ${experiment.title}`}
                          onClick={() => {
                            remove.mutate(experiment.id);
                          }}
                        >
                          Remove
                        </Button>
                      </span>
                    ),
                  },
                ]
              : []),
          ]}
        />
      )}
      {editable
        ? list.experiments.map((experiment) => <PrivateFiles key={experiment.id} target={target} experiment={experiment} />)
        : null}
      {editable && editing === null ? (
        <div>
          <Button
            onClick={() => {
              setEditing('new');
            }}
          >
            New experiment
          </Button>
        </div>
      ) : null}
      {editable && editing !== null ? (
        <ExperimentForm
          key={editing === 'new' ? 'new' : editing.id}
          target={target}
          editing={editing === 'new' ? null : editing}
          onDone={() => {
            setEditing(null);
          }}
        />
      ) : null}
    </div>
  );
}

function Correction({ target, list }: { target: Target; list: LabExperimentList }) {
  const [note, setNote] = useState('');
  const [untested, setUntested] = useState(false);
  const refresh = useRefresh(target);
  const correct = useMutation({
    mutationFn: () => correctLab(target.lab, target.version, note, untested),
    onSuccess: refresh,
  });
  return (
    <div className="flex flex-col gap-4">
      <p className="text-sm text-muted">
        Publish this version as a correction of the published one. Batches move to it, students keep their work and see
        what changed.
      </p>
      <Field label="What changed, in a sentence for students">
        {(control) => (
          <TextInput
            {...control}
            value={note}
            onChange={(event) => {
              setNote(event.target.value);
            }}
          />
        )}
      </Field>
      {list.readiness.trial_passed ? null : (
        <label className="flex items-center gap-2 text-sm">
          <input
            type="checkbox"
            checked={untested}
            onChange={(event) => {
              setUntested(event.target.checked);
            }}
          />
          Publish without a passing trial run
        </label>
      )}
      {correct.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {correct.error.message}
        </p>
      )}
      {correct.data === undefined ? null : (
        <div role="status" className="flex flex-col gap-2">
          <ChangeSummary notice={correct.data} />
          <ButtonLink to={timetablePath}>Timetable and booking</ButtonLink>
        </div>
      )}
      <div className="flex justify-end">
        <Button
          disabled={correct.isPending}
          onClick={() => {
            correct.mutate();
          }}
        >
          Publish as a correction
        </Button>
      </div>
    </div>
  );
}

export function CorrectionPanel({ lab, version }: Target) {
  const list = useQuery(experimentsQuery(lab, version));
  return (
    <Panel title="Publish as a correction">
      <QueryStatus query={list} loading="Loading the experiments" failure="The experiments could not be loaded">
        {(loaded) => <Correction target={{ lab, version }} list={loaded} />}
      </QueryStatus>
    </Panel>
  );
}

function CopyLab({ target }: { target: Target }) {
  const [slug, setSlug] = useState('');
  const [title, setTitle] = useState('');
  const navigate = useNavigate();
  const copy = useMutation({
    mutationFn: () => copyLab(target.lab, target.version, slug, title),
    onSuccess: ({ id }) => {
      void navigate(`/teaching/labs/${id}`);
    },
  });
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    copy.mutate();
  }
  return (
    <details>
      <summary className="cursor-pointer text-sm font-medium text-ink">Copy this lab</summary>
    <form aria-label="Copy this lab" onSubmit={submit} className="mt-3 flex flex-col gap-4">
      <p className="text-sm text-muted">Start a new lab from this version, with its files, experiments, solutions and checks.</p>
      <div className="grid gap-3 sm:grid-cols-2">
        <Field label="New code">
          {(control) => (
            <TextInput
              {...control}
              required
              value={slug}
              onChange={(event) => {
                setSlug(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="New title">
          {(control) => (
            <TextInput
              {...control}
              required
              value={title}
              onChange={(event) => {
                setTitle(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      {copy.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {copy.error.message}
        </p>
      )}
      <div>
        <Button type="submit" disabled={copy.isPending}>
          Copy to a new lab
        </Button>
      </div>
    </form>
    </details>
  );
}

export function ExperimentsPanel({
  lab,
  version,
  canEdit,
}: {
  lab: LabDetail;
  version: LabVersion;
  canEdit: boolean;
}) {
  const target = { lab: lab.id, version: version.number };
  const list = useQuery(experimentsQuery(lab.id, version.number));
  const draft = version.published_at === null;
  return (
    <Panel title={`Experiments of version ${String(version.number)}`}>
      <QueryStatus query={list} loading="Loading the experiments" failure="The experiments could not be loaded">
        {(loaded) => (
          <div className="flex flex-col gap-6">
            <ExperimentTable target={target} list={loaded} editable={canEdit && draft} />
            {loaded.experiments.length === 0 && loaded.readiness.warnings.length === 0 ? null : <Readiness list={loaded} />}
            {loaded.changes === null ? null : <ChangeSummary notice={loaded.changes} />}
            <CopyLab target={target} />
          </div>
        )}
      </QueryStatus>
    </Panel>
  );
}
