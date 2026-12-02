import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { isNotebook, useSubmitNotebook } from './api';
import { readText } from './readText';

const NOT_A_NOTEBOOK = 'This file is not a Jupyter notebook. Choose the .ipynb file of your lab.';

async function readNotebook(file: File) {
  try {
    const parsed: unknown = JSON.parse(await readText(file));
    return isNotebook(parsed) ? parsed : undefined;
  } catch {
    return undefined;
  }
}

export function SubmitForm({ assignment, title }: { assignment: string; title: string }) {
  const [file, setFile] = useState<File | undefined>(undefined);
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const submit = useSubmitNotebook(assignment);
  const show = useToasts((state) => state.show);

  async function handleSubmit(form: HTMLFormElement) {
    if (file === undefined) {
      setProblem('Choose your notebook file first.');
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
        show(`Submitted ${file.name} for ${title}. Grading starts in a moment.`, 'ok');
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
        label="Notebook file"
        hint="Your notebook is run again from the top in a clean environment; the outputs saved in the file are not used for the score."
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
          {submit.isPending ? 'Submitting' : 'Submit notebook'}
        </Button>
      </div>
    </form>
  );
}
