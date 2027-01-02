import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { importRoster, previewRoster, type CohortSummary, type RosterRoute } from './api';
import { refreshRoster } from './refreshRoster';

interface AddStudentProps {
  cohort: CohortSummary;
  route: RosterRoute;
}

function quoted(text: string) {
  return `"${text.trim().replaceAll('"', '""')}"`;
}

function AddStudentDialog({ cohort, route, onClose }: AddStudentProps & { onClose: () => void }) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const [roll, setRoll] = useState('');
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const add = useMutation({
    mutationFn: async () => {
      const csv = `roll_number,name,email\n${[roll, name, email].map(quoted).join(',')}\n`;
      const check = await previewRoster(cohort.id, csv, route);
      const wrong = check.errors[0];
      if (wrong !== undefined) {
        throw new Error(wrong.message);
      }
      if (check.added === 0) {
        throw new Error('A student with this roll number is already in the batch. To change details, import a class list.');
      }
      return importRoster(cohort.id, csv, route);
    },
    onSuccess: async () => {
      show(`${name.trim()} is now in ${cohort.name}.`, 'ok');
      onClose();
      await refreshRoster(client, cohort.id);
    },
  });
  const ready = roll.trim() !== '' && name.trim() !== '' && email.trim() !== '';

  function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (ready) {
      add.mutate();
    }
  }

  return (
    <Dialog title="Add a student" description={cohort.name} onClose={onClose}>
      <form noValidate onSubmit={onSubmit} className="flex flex-col gap-5">
        <Field label="Roll number">
          {(control) => (
            <TextInput
              {...control}
              value={roll}
              maxLength={20}
              onChange={(event) => {
                setRoll(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Student name">
          {(control) => (
            <TextInput
              {...control}
              value={name}
              maxLength={120}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Email" hint="The address they sign in with.">
          {(control) => (
            <TextInput
              {...control}
              type="email"
              value={email}
              maxLength={254}
              onChange={(event) => {
                setEmail(event.target.value);
              }}
            />
          )}
        </Field>
        {add.error === null ? null : (
          <p role="alert" className="text-sm text-err">
            {add.error.message}
          </p>
        )}
        <DialogActions>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={!ready} busy={add.isPending}>
            Add student
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

export function AddStudent({ cohort, route }: AddStudentProps) {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        onClick={() => {
          setOpen(true);
        }}
      >
        Add a student
      </Button>
      {open ? (
        <AddStudentDialog
          cohort={cohort}
          route={route}
          onClose={() => {
            setOpen(false);
          }}
        />
      ) : null}
    </>
  );
}
