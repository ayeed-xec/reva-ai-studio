import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { StudioApiError } from '../../api/client';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import {
  facultyChoicesQuery,
  joinTeam,
  leaveTeam,
  type LabDetail,
  type LabTeamMember,
  type LabTeamRole,
  type Teacher,
} from './api';
import { endOfDay, formatDate, roleLabels } from './labels';

const roleOptions = [
  { value: 'teacher', label: 'Teacher: publishes it to their own batches and grades' },
  { value: 'lead', label: 'Lead: edits the lab and publishes it' },
];

function useTeamChanges(lab: LabDetail) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const refresh = () => queryClient.invalidateQueries({ queryKey: ['labs'] });
  const add = useMutation({
    mutationFn: (input: { person: Teacher; role: LabTeamRole; until: string | null }) =>
      joinTeam(lab.id, input.person.id, input.role, input.until),
    onSuccess: async (_, { person, role }) => {
      await refresh();
      show(`${person.display_name} is now a ${roleLabels[role].toLowerCase()} of ${lab.title}.`, 'ok');
    },
  });
  const remove = useMutation({
    mutationFn: (member: LabTeamMember) => leaveTeam(lab.id, member.id),
    onSuccess: async (_, member) => {
      await refresh();
      show(`${member.display_name} was removed from ${lab.title}.`, 'info');
    },
  });
  return { add, remove };
}

interface AddFormProps {
  candidates: readonly Teacher[];
  pending: boolean;
  error: string | undefined;
  onAdd: (input: { person: Teacher; role: LabTeamRole; until: string | null }) => void;
}

function AddForm({ candidates, pending, error, onAdd }: AddFormProps) {
  const [person, setPerson] = useState('');
  const [role, setRole] = useState<LabTeamRole>('teacher');
  const [until, setUntil] = useState('');

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const chosen = candidates.find((candidate) => candidate.id === person);
    if (chosen !== undefined) {
      onAdd({ person: chosen, role, until: endOfDay(until) });
      setPerson('');
      setUntil('');
    }
  }

  if (candidates.length === 0) {
    return <p className="text-sm text-muted">Every faculty member who has signed in is already on this team.</p>;
  }

  return (
    <form aria-label="Add a teacher" onSubmit={submit} className="flex flex-col gap-4 pt-2">
      <div className="grid gap-4 sm:grid-cols-3">
        <Field label="Faculty member">
          {(control) => (
            <Select
              {...control}
              value={person}
              onChange={(event) => {
                setPerson(event.target.value);
              }}
              options={[
                { value: '', label: 'Choose a faculty member' },
                ...candidates.map((candidate) => ({ value: candidate.id, label: candidate.display_name })),
              ]}
            />
          )}
        </Field>
        <Field label="What will they do?">
          {(control) => (
            <Select
              {...control}
              value={role}
              options={roleOptions}
              onChange={(event) => {
                setRole(event.target.value as LabTeamRole);
              }}
            />
          )}
        </Field>
        <Field label="Until (optional)" hint="Leave empty to keep them on the team. Use it for a substitute.">
          {(control) => (
            <TextInput
              {...control}
              type="date"
              value={until}
              onChange={(event) => {
                setUntil(event.target.value);
              }}
            />
          )}
        </Field>
      </div>
      {error === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {error}
        </p>
      )}
      <div className="flex justify-end">
        <Button type="submit" variant="primary" disabled={person === '' || pending}>
          {pending ? 'Adding' : 'Add to the team'}
        </Button>
      </div>
    </form>
  );
}

function Candidates({ lab, pending, error, onAdd }: Omit<AddFormProps, 'candidates'> & { lab: LabDetail }) {
  const faculty = useQuery({ ...facultyChoicesQuery, retry: false });
  if (faculty.isPending) {
    return <LoadingState label="Loading the faculty list" />;
  }
  if (faculty.isError) {
    if (faculty.error instanceof StudioApiError && faculty.error.status === 403) {
      return (
        <p className="text-sm text-muted">
          You cannot look up faculty for this lab. Ask its lead or the AI Lab administrators to add the teacher.
        </p>
      );
    }
    return (
      <ErrorState
        title="The faculty list could not be loaded"
        detail="Check your network connection, then try again."
        onRetry={() => {
          void faculty.refetch();
        }}
      />
    );
  }
  const candidates = faculty.data.filter((member) => !lab.team.some((teammate) => teammate.id === member.id));
  return <AddForm candidates={candidates} pending={pending} error={error} onAdd={onAdd} />;
}

export function TeamPanel({ lab, canManage }: { lab: LabDetail; canManage: boolean }) {
  const { add, remove } = useTeamChanges(lab);
  return (
    <Panel title="Teaching team">
      <div className="flex flex-col gap-4">
        {lab.team.length === 0 ? (
          <p className="text-sm text-text">
            No one teaches this lab yet. Add a lead so a faculty member can build it, then add the teachers who will
            publish it to their batches.
          </p>
        ) : (
          <ul aria-label={`Teaching team of ${lab.title}`} className="flex flex-col divide-y divide-line">
            {lab.team.map((member) => (
              <li key={member.id} className="flex items-center justify-between gap-3 py-3">
                <span className="flex items-center flex-wrap gap-x-3 gap-y-1 text-base text-ink">
                  {member.display_name}
                  <Pill tone={member.role === 'lead' ? 'ok' : 'info'}>{roleLabels[member.role]}</Pill>
                  {member.until === null ? null : (
                    <span className="text-xs text-muted">{`until ${formatDate(member.until)}`}</span>
                  )}
                </span>
                {canManage ? (
                  <ConfirmButton
                    aria-label={`Remove ${member.display_name} from ${lab.title}`}
                    disabled={remove.isPending}
                    title={`Remove ${member.display_name} from ${lab.title}?`}
                    detail={`${member.display_name} can no longer edit, publish or grade this lab. You can add them again later.`}
                    confirm="Remove"
                    onConfirm={() => {
                      remove.mutate(member);
                    }}
                  >
                    Remove
                  </ConfirmButton>
                ) : null}
              </li>
            ))}
          </ul>
        )}
        {remove.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {remove.error.message}
          </p>
        )}
        {canManage ? (
          <Candidates
            lab={lab}
            pending={add.isPending}
            error={add.error?.message}
            onAdd={(input) => {
              add.mutate(input);
            }}
          />
        ) : (
          <p className="text-sm text-muted">Only the lead of this lab can change its team.</p>
        )}
      </div>
    </Panel>
  );
}
