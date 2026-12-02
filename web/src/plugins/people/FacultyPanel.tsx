import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, Select } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import {
  assignFaculty,
  cohortQuery,
  cohortsQuery,
  facultyQuery,
  unassignFaculty,
  usersQuery,
  type CohortSummary,
  type FacultyMember,
} from './api';

function useFacultyChanges(cohort: CohortSummary) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const refresh = () =>
    Promise.all(
      [cohortQuery(cohort.id).queryKey, cohortsQuery.queryKey, usersQuery.queryKey].map((queryKey) =>
        queryClient.invalidateQueries({ queryKey }),
      ),
    );
  const assign = useMutation({
    mutationFn: (member: FacultyMember) => assignFaculty(cohort.id, member.id),
    onSuccess: async (_, member) => {
      await refresh();
      show(`${member.display_name} now teaches ${cohort.name}.`, 'ok');
    },
  });
  const unassign = useMutation({
    mutationFn: (member: FacultyMember) => unassignFaculty(cohort.id, member.id),
    onSuccess: async (_, member) => {
      await refresh();
      show(`${member.display_name} no longer teaches ${cohort.name}.`, 'info');
    },
  });
  return { assign, unassign };
}

interface AssignFormProps {
  cohort: CohortSummary;
  members: readonly FacultyMember[];
  onAssign: (member: FacultyMember) => void;
  pending: boolean;
  error: string | undefined;
}

function AssignForm({ cohort, members, onAssign, pending, error }: AssignFormProps) {
  const [chosen, setChosen] = useState('');
  const available = members.filter((member) => !cohort.faculty.some((teacher) => teacher.id === member.id));
  if (members.length === 0) {
    return <p className="text-sm text-muted">No faculty member has signed in yet. Faculty appear here after their first sign-in.</p>;
  }
  if (available.length === 0) {
    return <p className="text-sm text-muted">Every faculty member who has signed in already teaches this batch.</p>;
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const member = available.find((candidate) => candidate.id === chosen);
    if (member !== undefined) {
      onAssign(member);
      setChosen('');
    }
  }

  return (
    <form aria-label={`Assign faculty to ${cohort.name}`} onSubmit={submit} className="flex flex-wrap items-end gap-3">
      <div className="min-w-60 flex-1">
        <Field label="Faculty member" error={error}>
          {(control) => (
            <Select
              {...control}
              value={chosen}
              onChange={(event) => {
                setChosen(event.target.value);
              }}
              options={[
                { value: '', label: 'Choose a faculty member' },
                ...available.map((member) => ({ value: member.id, label: member.display_name })),
              ]}
            />
          )}
        </Field>
      </div>
      <Button type="submit" variant="primary" disabled={chosen === '' || pending}>
        {pending ? 'Assigning' : 'Assign'}
      </Button>
    </form>
  );
}

export function FacultyPanel({ cohort }: { cohort: CohortSummary }) {
  const faculty = useQuery(facultyQuery);
  const { assign, unassign } = useFacultyChanges(cohort);
  return (
    <Panel title="Faculty">
      <div className="flex flex-col gap-4">
        {cohort.faculty.length === 0 ? (
          <p className="text-sm text-text">
            No faculty teach this batch yet. Until someone is assigned, no faculty member sees it.
          </p>
        ) : (
          <ul aria-label={`Faculty teaching ${cohort.name}`} className="flex flex-col divide-y divide-line">
            {cohort.faculty.map((member) => (
              <li key={member.id} className="flex items-center justify-between gap-3 py-2">
                <span className="text-sm text-ink">{member.display_name}</span>
                <Button
                  aria-label={`Remove ${member.display_name} from ${cohort.name}`}
                  disabled={unassign.isPending}
                  onClick={() => {
                    unassign.mutate(member);
                  }}
                >
                  Remove
                </Button>
              </li>
            ))}
          </ul>
        )}
        {unassign.error === null ? null : (
          <p role="alert" className="text-xs font-medium text-err">
            {unassign.error.message}
          </p>
        )}
        <QueryStatus query={faculty} loading="Loading the faculty list" failure="The faculty list could not be loaded">
          {(members) => (
            <AssignForm
              cohort={cohort}
              members={members}
              onAssign={(member) => {
                assign.mutate(member);
              }}
              pending={assign.isPending}
              error={assign.error?.message}
            />
          )}
        </QueryStatus>
      </div>
    </Panel>
  );
}
