import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, Select, TextInput } from '../../ui/Field';
import { Pill } from '../../ui/Pill';
import { MentorDetailsLine } from './MentorDetails';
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
  type TeacherRole,
} from './api';
import { roleLabel } from './describe';
import { fromStudioInput, STUDIO_TIME_ZONE } from '../../ui/formatDate';

interface Appointment {
  member: FacultyMember;
  role: TeacherRole;
  until: string | null;
}

const roleOptions = [
  { value: 'teacher', label: 'Teacher: publishes labs, grades and releases grades' },
  { value: 'teaching_assistant', label: 'Teaching assistant: sees the class list and grades only' },
];

function endOfDay(value: string) {
  return value === '' ? null : fromStudioInput(`${value}T23:59`);
}

const day = new Intl.DateTimeFormat('en-IN', { timeZone: STUDIO_TIME_ZONE, day: 'numeric', month: 'short' });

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
    mutationFn: ({ member, role, until }: Appointment) => assignFaculty(cohort.id, member.id, role, until),
    onSuccess: async (_, { member, role }) => {
      await refresh();
      show(
        `${member.display_name} is now ${role === 'teacher' ? 'a teacher' : 'a teaching assistant'} of ${cohort.name}.`,
        'ok',
      );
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
  onAssign: (appointment: Appointment) => void;
  pending: boolean;
  error: string | undefined;
}

function AssignForm({ cohort, members, onAssign, pending, error }: AssignFormProps) {
  const [chosen, setChosen] = useState('');
  const [role, setRole] = useState<TeacherRole>('teacher');
  const [until, setUntil] = useState('');
  const available = members.filter((member) => !cohort.faculty.some((teacher) => teacher.id === member.id));
  if (members.length === 0) {
    return <p className="text-sm text-muted">No faculty member has signed in yet. You can add them after their first sign-in.</p>;
  }
  if (available.length === 0) {
    return <p className="text-sm text-muted">Every faculty member who has signed in is already on this batch.</p>;
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const member = available.find((candidate) => candidate.id === chosen);
    if (member !== undefined) {
      onAssign({ member, role, until: endOfDay(until) });
      setChosen('');
      setUntil('');
    }
  }

  return (
    <form aria-label={`Assign faculty to ${cohort.name}`} onSubmit={submit} className="grid items-start gap-x-4 gap-y-4 md:grid-cols-2 xl:grid-cols-[1fr_1fr_11rem_auto]">
      <div className="min-w-0">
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
      <div className="min-w-0">
        <Field label="What will they do?">
          {(control) => (
            <Select
              {...control}
              value={role}
              options={roleOptions}
              onChange={(event) => {
                setRole(event.target.value as TeacherRole);
              }}
            />
          )}
        </Field>
      </div>
      <div className="min-w-0">
        <Field label="Until (optional)" hint="For a substitute.">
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
      <div className="flex justify-end xl:pt-7.5">
        <Button type="submit" variant="primary" disabled={chosen === '' || pending}>
          {pending ? 'Adding' : 'Add to this batch'}
        </Button>
      </div>
    </form>
  );
}

export function FacultyPanel({ cohort }: { cohort: CohortSummary }) {
  const faculty = useQuery(facultyQuery);
  const { assign, unassign } = useFacultyChanges(cohort);
  return (
    <Panel title="Teachers">
      <div className="flex flex-col gap-6">
        {cohort.faculty.length === 0 ? (
          <p className="text-sm text-text">
            No one teaches this batch yet. Add a teacher below; until then, no faculty member sees this batch.
          </p>
        ) : (
          <ul aria-label={`Teachers of ${cohort.name}`} className="flex flex-col divide-y divide-line/70">
            {cohort.faculty.map((member) => (
              <li key={member.id} className="flex items-center justify-between gap-3 py-3">
                <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-1 text-base font-medium text-ink">
                  {member.display_name}
                  <Pill tone={member.role === 'teacher' ? 'ok' : 'info'}>{roleLabel(member)}</Pill>
                  {member.until === null ? null : (
                    <span className="text-sm font-normal text-muted">{`until ${day.format(new Date(member.until))}`}</span>
                  )}
                  {member.role === 'teacher' ? <MentorDetailsLine user={member.id} /> : null}
                </span>
                <ConfirmButton
                  aria-label={`Remove ${member.display_name} from ${cohort.name}`}
                  disabled={unassign.isPending}
                  title={`Remove ${member.display_name}?`}
                  detail={`They will no longer see the students, labs and grades of ${cohort.name}. You can add them again.`}
                  confirm="Remove"
                  danger
                  onConfirm={() => {
                    unassign.mutate(member);
                  }}
                >
                  Remove
                </ConfirmButton>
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
              onAssign={(appointment) => {
                assign.mutate(appointment);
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
