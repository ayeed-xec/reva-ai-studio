import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { installAsFaculty, pagesQuery } from './api';
import { CredentialsPanel } from './CredentialsPanel';

export function FacultyAddAddon() {
  const queryClient = useQueryClient();
  const [open, setOpen] = useState(false);
  const [address, setAddress] = useState('');
  const add = useMutation({
    mutationFn: () => installAsFaculty({ manifest_url: address.trim() }),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: pagesQuery.queryKey }),
  });

  function close() {
    setOpen(false);
    setAddress('');
    add.reset();
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    add.mutate();
  }

  if (add.data?.credentials) {
    return <CredentialsPanel name={add.data.installation.name} credentials={add.data.credentials} onDone={close} />;
  }
  if (add.data !== undefined) {
    return (
      <Panel title={`${add.data.installation.name} is waiting for approval`} actions={<Button onClick={close}>Done</Button>}>
        <p role="status" className="text-sm text-text">
          An administrator reviews what it asks for and turns it on. Its pages appear here once they do.
        </p>
      </Panel>
    );
  }
  if (!open) {
    return (
      <div>
        <Button
          onClick={() => {
            setOpen(true);
          }}
        >
          Add an add-on for your classes
        </Button>
      </div>
    );
  }
  return (
    <Panel title="Add an add-on for your classes" actions={<Button onClick={close}>Cancel</Button>}>
      <form aria-label="Add an add-on for your classes" onSubmit={submit} className="flex flex-col gap-4">
        <Field
          label="Add-on address"
          hint="The address its developer gave you, such as https://addons.example.edu/attendance/plugin.json."
        >
          {(control) => (
            <TextInput
              {...control}
              type="url"
              required
              value={address}
              onChange={(event) => {
                setAddress(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-sm text-muted">It only ever sees what the person using it may see.</p>
          <Button type="submit" variant="primary" disabled={add.isPending}>
            {add.isPending ? 'Adding the add-on' : 'Add it'}
          </Button>
        </div>
        {add.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {add.error.message}
          </p>
        )}
      </form>
    </Panel>
  );
}
