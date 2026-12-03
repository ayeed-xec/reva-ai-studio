import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { accessKey, peopleQuery, removeRole, rolesQuery, type AccessAssignment, type AccessPersonRoles } from './api';
import { GiveRoleForm } from './GiveRoleForm';
import { momentText, untilText, usePlaces, type Places } from './places';

function sourceText(assignment: AccessAssignment): string {
  if (assignment.source === 'directory') {
    return 'From REVA sign-in';
  }
  if (assignment.source === 'system') {
    return 'Set up by the studio';
  }
  const by = assignment.granted_by?.display_name ?? 'an administrator';
  return `Added by ${by} on ${momentText(assignment.created_at)}`;
}

function heldText(assignment: AccessAssignment, places: Places): string {
  return [assignment.role.name, places.nameOf(assignment.scope), untilText(assignment.expires_at)]
    .filter((part) => part !== null)
    .join(', ');
}

interface HeldRoleProps {
  editable: boolean;
  person: AccessPersonRoles;
  assignment: AccessAssignment;
  places: Places;
}

function HeldRole({ editable, person, assignment, places }: HeldRoleProps) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const remove = useMutation({
    mutationFn: () => removeRole(assignment.id),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: accessKey });
      show(`${person.display_name} no longer holds the role ${assignment.role.name}.`, 'ok');
    },
  });
  return (
    <li className="flex flex-col gap-0.5 py-1">
      <span className="flex flex-wrap items-center gap-2">
        {heldText(assignment, places)}
        {assignment.source === 'directory' ? (
          <span className="text-xs text-muted">Change this in REVA&apos;s directory.</span>
        ) : !editable ? null : (
          <Button
            aria-label={`Remove ${assignment.role.name} from ${person.display_name}`}
            disabled={remove.isPending}
            onClick={() => {
              remove.mutate();
            }}
          >
            Remove
          </Button>
        )}
      </span>
      <span className="text-xs text-muted">{sourceText(assignment)}</span>
      {remove.error === null ? null : (
        <span role="alert" className="text-xs font-medium text-err">
          {remove.error.message}
        </span>
      )}
    </li>
  );
}

export function PeopleTab({ editable }: { editable: boolean }) {
  const people = useQuery(peopleQuery);
  const roles = useQuery(rolesQuery);
  const places = usePlaces();
  const [giving, setGiving] = useState<string | null>(null);
  return (
    <QueryStatus query={people} loading="Loading people" failure="People could not be loaded">
      {(everyone) => {
        const giver = everyone.find((person) => person.id === giving);
        return (
          <div className="flex flex-col gap-4">
            {giver === undefined || roles.data === undefined ? null : (
              <GiveRoleForm
                key={giver.id}
                person={giver}
                roles={roles.data}
                places={places}
                onDone={() => {
                  setGiving(null);
                }}
              />
            )}
            <Panel title="People and their roles" flush>
              {everyone.length === 0 ? (
                <EmptyState
                  title="Nobody has signed in yet"
                  detail="People appear here after their first sign-in with their REVA account. Then you can give them a role."
                />
              ) : (
                <Table
                  caption="People and their roles"
                  rows={everyone}
                  rowKey={(person) => person.id}
                  columns={[
                    { header: 'Person', cell: (person) => person.display_name },
                    {
                      header: 'Roles',
                      cell: (person) =>
                        person.assignments.length === 0 ? (
                          'No roles yet'
                        ) : (
                          <ul>
                            {person.assignments.map((assignment) => (
                              <HeldRole
                                key={assignment.id}
                                editable={editable}
                                person={person}
                                assignment={assignment}
                                places={places}
                              />
                            ))}
                          </ul>
                        ),
                    },
                    ...(editable
                      ? [
                          {
                            header: 'Give a role',
                            cell: (person: AccessPersonRoles) => (
                              <Button
                                aria-label={`Give a role to ${person.display_name}`}
                                onClick={() => {
                                  setGiving(person.id);
                                }}
                              >
                                Give a role
                              </Button>
                            ),
                          },
                        ]
                      : []),
                  ]}
                />
              )}
            </Panel>
          </div>
        );
      }}
    </QueryStatus>
  );
}
