import { useState, type FormEvent } from 'react';
import { StudioApiError } from '../../api/client';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { useSaveVersion } from './api';
import { byteSize } from './jupyter';
import { tooLarge } from './versionLabels';

const NOTE_LIMIT = 200;
const LARGEST_BYTES = 20 * 1024 * 1024;
const STILL_OPENING = 'Your notebook is still opening. Try again in a moment.';

interface SaveVersionDialogProps {
  lab: string;
  current: () => Promise<string | null>;
  needsCopy: boolean;
  onClose: () => void;
}

export function SaveVersionDialog({ lab, current, needsCopy, onClose }: SaveVersionDialogProps) {
  const save = useSaveVersion(lab);
  const show = useToasts((state) => state.show);
  const [note, setNote] = useState('');
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const [reading, setReading] = useState(false);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    setProblem(undefined);
    setReading(true);
    current().then(
      (notebook) => {
        setReading(false);
        if (needsCopy && notebook === null) {
          setProblem(STILL_OPENING);
          return;
        }
        if (notebook !== null && byteSize(notebook) > LARGEST_BYTES) {
          setProblem(tooLarge);
          return;
        }
        save.mutate(
          { note: note.trim(), notebook },
          {
            onSuccess: () => {
              show('Saved a version of your notebook.', 'ok');
              onClose();
            },
            onError: (error) => {
              setProblem(
                error instanceof StudioApiError ? error.message : 'The version could not be saved. Try again.',
              );
            },
          },
        );
      },
      () => {
        setReading(false);
        setProblem('Your notebook could not be read. Use File, then Save, inside the notebook, and try again.');
      },
    );
  };

  return (
    <Dialog title="Save version" onClose={onClose}>
      <form className="flex flex-col gap-3" onSubmit={submit}>
        <p className="text-sm text-text">
          Keeps a copy of your notebook as it is now, with its outputs. You can open it, compare it or restore it later.
        </p>
        <Field label="Note (optional)" hint="For example: before trying a bigger learning rate." error={problem}>
          {(control) => (
            <TextInput
              {...control}
              value={note}
              maxLength={NOTE_LIMIT}
              onChange={(event) => {
                setNote(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={reading || save.isPending}>
            Save version
          </Button>
        </div>
      </form>
    </Dialog>
  );
}
