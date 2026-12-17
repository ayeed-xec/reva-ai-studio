import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { StudioApiError } from '../../api/client';
import { Field, Select } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { staffDetailsQuery, type UserSummary } from './api';
import { StaffDetailsForm } from './StaffDetailsForm';

export function MentorDetailsPanel({ users }: { users: readonly UserSummary[] }) {
  const mentors = users.filter((user) => user.roles.some((role) => role.key === 'faculty'));
  const [chosen, setChosen] = useState('');
  const mentor = mentors.find((user) => user.id === chosen);
  if (mentors.length === 0) {
    return null;
  }
  return (
    <Panel title="Mentor details">
      <div className="grid gap-3">
        <Field label="Mentor" hint="Employee ID, department and phone. Only admins and the mentor can see these.">
          {(control) => (
            <Select
              {...control}
              value={chosen}
              options={[
                { value: '', label: 'Choose a mentor' },
                ...mentors.map((user) => ({ value: user.id, label: user.display_name })),
              ]}
              onChange={(event) => {
                setChosen(event.target.value);
              }}
            />
          )}
        </Field>
        {mentor === undefined ? null : <StaffDetailsForm key={mentor.id} user={mentor.id} name={mentor.display_name} />}
      </div>
    </Panel>
  );
}

export function MentorDetailsLine({ user }: { user: string }) {
  const query = useQuery({ ...staffDetailsQuery(user), retry: false });
  if (query.data === undefined) {
    if (query.error instanceof StudioApiError && query.error.status !== 422) {
      return <span className="text-xs text-muted">Details could not be loaded</span>;
    }
    return null;
  }
  const parts = [
    query.data.employee_id === null || query.data.employee_id === undefined ? null : `ID ${query.data.employee_id}`,
    query.data.department ?? null,
    query.data.phone ?? null,
  ].filter((part) => part !== null);
  return <span className="text-xs text-muted">{parts.length === 0 ? 'No staff details yet' : parts.join(' · ')}</span>;
}
