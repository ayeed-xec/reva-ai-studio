import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { accessKey, giveRole, type AccessPersonRoles, type AccessRole } from './api';
import { appliesTo, endOfDay, type Places } from './places';

interface GiveRoleFormProps {
  person: AccessPersonRoles;
  roles: readonly AccessRole[];
  places: Places;
  onDone: () => void;
}

export function GiveRoleForm({ person, roles, places, onDone }: GiveRoleFormProps) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [roleId, setRoleId] = useState('');
  const [placeId, setPlaceId] = useState('');
  const [until, setUntil] = useState('');
  const role = roles.find((candidate) => candidate.id === roleId);
  const choices = role?.scope === 'batch' ? places.batches : role?.scope === 'lab' ? places.labs : [];
  const give = useMutation({
    mutationFn: () => {
      const scope =
        role === undefined || role.scope === 'global' ? null : { kind: role.scope, id: placeId };
      return giveRole({
        user: person.id,
        role: roleId,
        scope,
        expires_at: until === '' ? null : endOfDay(until),
      });
    },
    onSuccess: async (assignment) => {
      await queryClient.invalidateQueries({ queryKey: accessKey });
      show(`${person.display_name} now holds the role ${assignment.role.name}. Find it in History.`, 'ok');
      onDone();
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    give.mutate();
  }

  function pickRole(id: string) {
    setRoleId(id);
    setPlaceId('');
  }

  const title = `Give a role to ${person.display_name}`;
  return (
    <Panel title={title}>
      <form aria-label={title} onSubmit={submit} className="flex flex-col gap-4">
        <div className="grid gap-3 md:grid-cols-3">
          <Field label="Role">
            {(control) => (
              <Select
                {...control}
                required
                options={[
                  { value: '', label: 'Choose a role' },
                  ...roles.map((candidate) => ({
                    value: candidate.id,
                    label: `${candidate.name} (${appliesTo(candidate.scope)})`,
                  })),
                ]}
                value={roleId}
                onChange={(event) => {
                  pickRole(event.target.value);
                }}
              />
            )}
          </Field>
          {role === undefined || role.scope === 'global' ? null : (
            <Field
              label={role.scope === 'batch' ? 'Which batch?' : 'Which lab?'}
              {...(choices.length === 0 ? { hint: 'There is nothing to choose yet. Create it first.' } : {})}
            >
              {(control) => (
                <Select
                  {...control}
                  required
                  options={[
                    { value: '', label: role.scope === 'batch' ? 'Choose a batch' : 'Choose a lab' },
                    ...choices.map((place) => ({ value: place.id, label: place.name })),
                  ]}
                  value={placeId}
                  onChange={(event) => {
                    setPlaceId(event.target.value);
                  }}
                />
              )}
            </Field>
          )}
          <Field label="Until (optional)" hint="Leave empty to keep the role until you remove it.">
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
        {give.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {give.error.message}
          </p>
        )}
        <div className="flex gap-2">
          <Button type="submit" variant="primary" disabled={give.isPending}>
            Give role
          </Button>
          <Button onClick={onDone}>Cancel</Button>
        </div>
      </form>
    </Panel>
  );
}
