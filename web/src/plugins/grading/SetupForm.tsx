import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { useSetUpGrading } from './api';
import { readText } from './readText';

const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

function text(form: FormData, name: string) {
  const value = form.get(name);
  return typeof value === 'string' ? value.trim() : '';
}

export function SetupForm() {
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const setUp = useSetUpGrading();
  const show = useToasts((state) => state.show);

  async function handleSubmit(form: HTMLFormElement) {
    const fields = new FormData(form);
    const assignment = text(fields, 'assignment');
    const lab = text(fields, 'lab');
    const checks = fields.get('checks');
    if (!UUID.test(assignment) || !UUID.test(lab)) {
      setProblem('Copy the assignment and lab ids from the lab page; each looks like 0193a5d2-7c4e-7a10-9f00-00000000a001.');
      return;
    }
    if (!(checks instanceof File) || checks.size === 0) {
      setProblem('Choose the checks.py file for this lab.');
      return;
    }
    setProblem(undefined);
    const title = text(fields, 'title');
    setUp.mutate(
      {
        assignment,
        setup: {
          lab_id: lab,
          title,
          checks: await readText(checks),
          time_limit_seconds: Number(text(fields, 'limit')),
          points_possible: Number(text(fields, 'points')),
        },
      },
      {
        onSuccess: () => {
          show(`Grading is set up for ${title}.`, 'ok');
          form.reset();
        },
      },
    );
  }

  return (
    <form
      className="grid gap-3 sm:grid-cols-2"
      onSubmit={(event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        void handleSubmit(event.currentTarget);
      }}
    >
      <Field label="Assignment id">{(control) => <TextInput {...control} name="assignment" required />}</Field>
      <Field label="Lab id">{(control) => <TextInput {...control} name="lab" required />}</Field>
      <Field label="Title">{(control) => <TextInput {...control} name="title" required />}</Field>
      <Field label="checks.py" hint="Each check_ function is one check; its points parameter sets what it is worth.">
        {(control) => <TextInput {...control} name="checks" type="file" accept=".py,text/x-python" required />}
      </Field>
      <Field label="Time limit in seconds" hint="Between 10 and 180.">
        {(control) => (
          <TextInput {...control} name="limit" type="number" min={10} max={180} defaultValue={120} required />
        )}
      </Field>
      <Field label="Points" hint="Must equal the points of all checks together." error={problem ?? setUp.error?.message}>
        {(control) => <TextInput {...control} name="points" type="number" min={1} defaultValue={10} required />}
      </Field>
      <div>
        <Button type="submit" variant="primary" disabled={setUp.isPending}>
          {setUp.isPending ? 'Saving' : 'Save grading'}
        </Button>
      </div>
    </form>
  );
}
