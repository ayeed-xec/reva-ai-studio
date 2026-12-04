import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { isNotebook, useSubmitNotebook } from './api';
import { readText } from '../../ui/readText';

const NOT_A_NOTEBOOK = 'This file is not a Jupyter notebook. Choose the .ipynb file of your lab.';

async function readNotebook(file: File) {
  try {
    const parsed: unknown = JSON.parse(await readText(file));
    return isNotebook(parsed) ? parsed : undefined;
  } catch {
    return undefined;
  }
}

export function SubmitForm({ assignment, title, again }: { assignment: string; title: string; again: boolean }) {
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
    submit.mutate(notebook, {
      onSuccess: () => {
        show(`Submitted ${file.name} for ${title}. It is being graded now; this page updates by itself.`, 'ok');
        form.reset();
        setFile(undefined);
      },
    });
  }

  return (
    <form
      className="flex flex-col gap-3"
      onSubmit={(event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        void handleSubmit(event.currentTarget);
      }}
    >
      <Field
        label="Your notebook (.ipynb file)"
        hint={`1 In your notebook, choose File > Download .ipynb. 2 Choose that file here. 3 Press ${label}. We run it again from the top, so make sure every cell runs in order.`}
        error={problem ?? submit.error?.message}
      >
        {(control) => (
          <TextInput
            {...control}
            type="file"
            accept=".ipynb,application/x-ipynb+json"
            onChange={(event) => {
              setFile(event.currentTarget.files?.[0]);
              setProblem(undefined);
            }}
          />
        )}
      </Field>
      <div>
        <Button type="submit" variant="primary" disabled={submit.isPending}>
          {submit.isPending ? 'Submitting' : label}
        </Button>
      </div>
    </form>
  );
}
