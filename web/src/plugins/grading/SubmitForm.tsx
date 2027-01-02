import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { ConfirmDialog } from '../../ui/Dialog';
import { readText } from '../../ui/readText';
import { isNotebook, useSubmitNotebook, type MySubmission, type Notebook } from './api';
import { scoreText } from './display';

const NOT_A_NOTEBOOK = 'This file is not a Jupyter notebook. Choose the .ipynb file of your lab.';

async function readNotebook(file: File) {
  try {
    const parsed: unknown = JSON.parse(await readText(file));
    return isNotebook(parsed) ? parsed : undefined;
  } catch {
    return undefined;
  }
}

interface SubmitFormProps {
  assignment: string;
  title: string;
  latest: MySubmission | undefined;
  late: boolean;
}

interface Ready {
  notebook: Notebook;
  name: string;
  form: HTMLFormElement;
}

export function SubmitForm({ assignment, title, latest, late }: SubmitFormProps) {
  const again = latest !== undefined;
  const score = latest?.score ?? null;
  const [replacing, setReplacing] = useState<Ready | undefined>(undefined);
  const [file, setFile] = useState<File | undefined>(undefined);
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const submit = useSubmitNotebook(assignment);
  const show = useToasts((state) => state.show);
  const label = again ? 'Submit again' : 'Submit my work';

  async function handleSubmit(form: HTMLFormElement) {
    if (file === undefined) {
      setProblem(`Choose your notebook file first, then press ${label}.`);
      return;
    }
    const notebook = await readNotebook(file);
    if (notebook === undefined) {
      setProblem(NOT_A_NOTEBOOK);
      return;
    }
    setProblem(undefined);
    const ready = { notebook, name: file.name, form };
    if (score !== null && latest?.state === 'graded') {
      setReplacing(ready);
    } else {
      send(ready);
    }
  }

  function send({ notebook, name, form }: Ready) {
    submit.mutate(notebook, {
      onSuccess: () => {
        show(`Submitted ${name} for ${title}. It is being graded now; this page updates by itself.`, 'ok');
        form.reset();
        setFile(undefined);
      },
    });
  }

  return (
    <form
      className="flex flex-col gap-5"
      onSubmit={(event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        void handleSubmit(event.currentTarget);
      }}
    >
      <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm text-text">
        <li>In your notebook, choose File, then Download .ipynb.</li>
        <li>Choose that file here.</li>
        <li>Press {label}.</li>
      </ol>
      <Field
        label="Your notebook (.ipynb file)"
        error={problem ?? submit.error?.message}
      >
        {(control) => (
          <input
            {...control}
            type="file"
            className="w-full min-w-0 cursor-pointer rounded-box bg-side p-2 text-sm text-text file:mr-4 file:h-9 file:cursor-pointer file:rounded-pill file:border file:border-line-strong file:bg-bg file:px-4 file:text-sm file:font-medium file:text-ink hover:bg-hover aria-invalid:border aria-invalid:border-err"
            accept=".ipynb,application/x-ipynb+json"
            onChange={(event) => {
              setFile(event.currentTarget.files?.[0]);
              setProblem(undefined);
            }}
          />
        )}
      </Field>
      <div className="flex justify-end">
        <Button type="submit" variant="primary" disabled={submit.isPending}>
          {submit.isPending ? 'Submitting' : label}
        </Button>
      </div>
      {replacing === undefined ? null : (
        <ConfirmDialog
          title={`Replace your score of ${scoreText(score)}?`}
          detail={`Your latest submission counts, even if it scores lower.${late ? ' The due date has passed, so it will be marked Late.' : ''}`}
          confirm="Submit again"
          dismiss="Keep my score"
          onConfirm={() => {
            setReplacing(undefined);
            send(replacing);
          }}
          onClose={() => {
            setReplacing(undefined);
          }}
        />
      )}
    </form>
  );
}
