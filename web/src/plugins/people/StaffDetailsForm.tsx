import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { QueryStatus } from '../../shell/QueryStatus';
import { useToasts } from '../../ui/toasts';
import { saveStaffDetails, staffDetailsQuery, type StaffDetails } from './api';
import { checkStaffDetails } from './staffDetails';

interface StaffDetailsFormProps {
  user: string | null;
  name: string;
}

function DetailsEditor({ user, name, saved }: StaffDetailsFormProps & { saved: StaffDetails }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [details, setDetails] = useState<StaffDetails>(saved);
  const problems = checkStaffDetails(details);
  const save = useMutation({
    mutationFn: () => saveStaffDetails(user, details),
    onSuccess: async (stored) => {
      setDetails(stored);
      show(user === null ? 'Saved your details.' : `Saved the details of ${name}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['people', 'staff-details'] });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (Object.keys(problems).length === 0) {
      save.mutate();
    }
  }

  const field = (key: keyof StaffDetails, label: string, hint: string, maxLength: number) => (
    <Field label={label} hint={hint} error={problems[key]}>
      {(control) => (
        <TextInput
          {...control}
          maxLength={maxLength}
          value={details[key] ?? ''}
          onChange={(event) => {
            setDetails({ ...details, [key]: event.target.value });
          }}
        />
      )}
    </Field>
  );

  return (
    <form aria-label={`Staff details of ${name}`} onSubmit={submit} className="grid gap-5">
      <p className="text-sm text-muted">
        {user === null ? 'Only you and the AI Lab administrators can see these.' : `Only ${name} and the administrators can see these.`}
      </p>
      <div className="grid gap-4 md:grid-cols-3">
        {field('employee_id', 'Employee ID', `As on ${user === null ? 'your' : 'their'} REVA staff card.`, 32)}
        {field('department', 'Department', 'For example, Computer Science.', 100)}
        {field('phone', 'Phone', 'A number the administrators can reach.', 21)}
      </div>
      {save.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {save.error.message}
        </p>
      )}
      <div className="flex justify-end">
        <Button type="submit" variant="primary" disabled={save.isPending || Object.keys(problems).length > 0}>
          Save details
        </Button>
      </div>
    </form>
  );
}

export function StaffDetailsForm({ user, name }: StaffDetailsFormProps) {
  const query = useQuery(staffDetailsQuery(user));
  return (
    <Panel title="Staff details">
      <QueryStatus query={query} loading="Loading staff details" failure="Staff details could not be loaded">
        {(saved) => <DetailsEditor user={user} name={name} saved={saved} />}
      </QueryStatus>
    </Panel>
  );
}
