import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { useGrantExtension } from './api';
import { Dialog } from '../../ui/Dialog';
import { when } from './display';

const DAY_MS = 24 * 60 * 60 * 1000;

function localInput(date: Date) {
  const shifted = new Date(date.getTime() - date.getTimezoneOffset() * 60 * 1000);
  return shifted.toISOString().slice(0, 16);
}

interface ExtensionDialogProps {
  assignment: string;
  student: string;
  studentName: string;
  currentDue: string;
  onClose: () => void;
}

export function ExtensionDialog({ assignment, student, studentName, currentDue, onClose }: ExtensionDialogProps) {
  const [due, setDue] = useState(localInput(new Date(new Date(currentDue).getTime() + DAY_MS)));
  const [reason, setReason] = useState('');
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const grant = useGrantExtension(assignment);
  const show = useToasts((state) => state.show);

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const date = new Date(due);
    if (due === '' || Number.isNaN(date.getTime()) || reason.trim() === '') {
      setProblem('Choose the new due date and give a short reason.');
      return;
    }
    setProblem(undefined);
    grant.mutate(
      { student, request: { due_at: date.toISOString(), reason: reason.trim() } },
      {
        onSuccess: (saved) => {
          show(`${saved.student_name} can now submit until ${when(saved.due_at)}.`, 'ok');
          onClose();
        },
      },
    );
  }

  return (
    <Dialog title={`Give ${studentName} more time`} onClose={onClose}>
      <form className="flex flex-col gap-3" onSubmit={handleSubmit}>
        <p className="text-sm text-muted">{`The class due date is ${when(currentDue)}. Only ${studentName} gets the new date.`}</p>
        <Field label="New due date and time">
          {(control) => (
            <TextInput
              {...control}
              type="datetime-local"
              value={due}
              onChange={(event) => {
                setDue(event.currentTarget.value);
              }}
            />
          )}
        </Field>
        <Field label="Reason (the student will see this)" error={problem ?? grant.error?.message}>
          {(control) => (
            <TextArea
              {...control}
              value={reason}
              onChange={(event) => {
                setReason(event.currentTarget.value);
              }}
            />
          )}
        </Field>
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={grant.isPending}>
            {grant.isPending ? 'Saving' : 'Give extension'}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
