import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmDialog, Dialog } from '../../ui/Dialog';
import { TextInput } from '../../ui/Field';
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
  const [asking, setAsking] = useState(false);
  const place = places.nameOf(assignment.scope);
  const remove = useMutation({
    mutationFn: () => removeRole(assignment.id),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: accessKey });
      show(`${person.display_name} no longer holds the role ${assignment.role.name}.`, 'ok');
    },
  });
  return (
    <li className="flex flex-col gap-1 text-sm">
      <div className="flex items-center gap-4">
      <span className="mr-auto flex min-w-0 flex-col gap-0.5">
        <span className="text-ink">{heldText(assignment, places)}</span>
        <span className="text-xs text-muted">{sourceText(assignment)}</span>
        {assignment.source === 'directory' ? (
          <span className="text-xs text-muted">Change this in REVA&apos;s directory.</span>
        ) : null}
      </span>
      {assignment.source === 'directory' || !editable ? null : (
          <Button
            size="sm"
            aria-label={`Remove ${assignment.role.name} from ${person.display_name}`}
            disabled={remove.isPending}
            onClick={() => {
              setAsking(true);
            }}
          >
            Remove
          </Button>
        )}
      </div>
      {asking ? (
        <ConfirmDialog
          title={`Remove ${assignment.role.name} from ${person.display_name}?`}
          detail={`They lose what this role allows${place === null ? '' : ` in ${place}`} on their next click. You can give the role again later.`}
          confirm="Remove role"
          danger
          onConfirm={() => {
            setAsking(false);
            remove.mutate();
          }}
          onClose={() => {
            setAsking(false);
          }}
        />
      ) : null}
      {remove.error === null ? null : (
        <span role="alert" className="text-xs font-medium text-err">
          {remove.error.message}
        </span>
      )}
    </li>
  );
}

const shownAtFirst = 3;

interface PersonRowProps {
  editable: boolean;
  person: AccessPersonRoles;
  places: Places;
  onGive: () => void;
}

function PersonRow({ editable, person, places, onGive }: PersonRowProps) {
  const [all, setAll] = useState(false);
  const hidden = person.assignments.length - shownAtFirst;
  const shown = all ? person.assignments : person.assignments.slice(0, shownAtFirst);
  return (
    <li className="grid items-start gap-x-8 gap-y-3 px-6 py-5 md:grid-cols-[13rem_minmax(0,1fr)_auto]">
      <span className="text-base font-medium break-words text-ink">{person.display_name}</span>
      <div className="flex min-w-0 flex-col items-start gap-3">
        {person.assignments.length === 0 ? (
          <span className="text-sm text-muted">No roles yet</span>
        ) : (
          <ul aria-label={`Roles of ${person.display_name}`} className="flex w-full flex-col gap-3">
            {shown.map((assignment) => (
              <HeldRole
                key={assignment.id}
                editable={editable}
                person={person}
                assignment={assignment}
                places={places}
              />
            ))}
          </ul>
        )}
        {hidden > 0 ? (
          <Button
            size="sm"
            aria-expanded={all}
            aria-label={`${all ? 'Show fewer' : `Show ${String(hidden)} more`} roles of ${person.display_name}`}
            onClick={() => {
              setAll(!all);
            }}
          >
            {all ? 'Show fewer' : `Show ${String(hidden)} more`}
          </Button>
        ) : null}
      </div>
      {editable ? (
        <div>
          <Button aria-label={`Give a role to ${person.display_name}`} onClick={onGive}>
            Give a role
          </Button>
        </div>
      ) : null}
    </li>
  );
}

function matches(person: AccessPersonRoles, words: string) {
  const text = [person.display_name, ...person.assignments.map((held) => held.role.name)].join(' ').toLowerCase();
  return text.includes(words.trim().toLowerCase());
}

export function PeopleTab({ editable }: { editable: boolean }) {
  const people = useQuery(peopleQuery);
  const roles = useQuery(rolesQuery);
  const places = usePlaces();
  const [giving, setGiving] = useState<string | null>(null);
  const [words, setWords] = useState('');
  const close = () => {
    setGiving(null);
  };
  return (
    <QueryStatus query={people} loading="Loading people" failure="People could not be loaded">
      {(everyone) => {
        const giver = everyone.find((person) => person.id === giving);
        if (everyone.length === 0) {
          return (
            <EmptyState
              title="Nobody has signed in yet"
              detail="People appear here after their first sign-in with their REVA account. Then you can give them a role."
            />
          );
        }
        const found = everyone.filter((person) => matches(person, words));
        return (
          <div className="flex flex-col gap-5">
            {giver === undefined || roles.data === undefined ? null : (
              <Dialog wide title={`Give a role to ${giver.display_name}`} onClose={close}>
                <GiveRoleForm key={giver.id} person={giver} roles={roles.data} places={places} onDone={close} />
              </Dialog>
            )}
            <div className="w-full sm:w-80">
              <TextInput
                type="search"
                aria-label="Find a person or a role"
                placeholder="Find a person or a role"
                value={words}
                onChange={(event) => {
                  setWords(event.target.value);
                }}
              />
            </div>
            {found.length === 0 ? (
              <p role="status" className="py-6 text-base text-muted">
                No person or role matches what you typed.
              </p>
            ) : (
              <ul
                aria-label="People and their roles"
                className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell"
              >
                {found.map((person) => (
                  <PersonRow
                    key={person.id}
                    editable={editable}
                    person={person}
                    places={places}
                    onGive={() => {
                      setGiving(person.id);
                    }}
                  />
                ))}
              </ul>
            )}
          </div>
        );
      }}
    </QueryStatus>
  );
}
