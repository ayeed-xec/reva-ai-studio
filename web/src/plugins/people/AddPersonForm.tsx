import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { addPerson, assignFaculty, cohortsQuery, studioRolesQuery } from './api';
import { personaRoles } from './personas';

export function AddPersonForm({ onDone }: { onDone: () => void }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const roles = personaRoles(useQuery(studioRolesQuery).data ?? []);
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [roleId, setRoleId] = useState('');
  const [classes, setClasses] = useState<ReadonlySet<string>>(new Set());
  const role = roles.find((choice) => choice.id === roleId) ?? roles.find((choice) => choice.key === 'student');
  const teaches = role?.key === 'faculty';
  const cohorts = useQuery({ ...cohortsQuery, enabled: teaches });
  const add = useMutation({
    mutationFn: async () => {
      if (role === undefined) {
        throw new Error('The roles could not be loaded. Reload the page and try again.');
      }
      const id = await addPerson({ display_name: name.trim(), email: email.trim(), role: role.id });
      if (teaches) {
        for (const cohort of classes) {
          await assignFaculty(cohort, id, 'teacher', null);
        }
      }
      return role.name;
    },
    onSuccess: async (roleName) => {
      show(`Added ${name.trim()} as ${roleName}. They get this role when they first sign in with ${email.trim()}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['people'] });
      onDone();
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    add.mutate();
  }

  return (
    <Panel title="Add a person">
      <form aria-label="Add a person" onSubmit={submit} className="grid gap-5">
        <p className="text-sm text-muted">
          For someone who has not signed in yet. Anyone you do not add becomes a Student at their first sign-in.
        </p>
        <div className="grid gap-4 md:grid-cols-3 md:items-start">
          <Field label="Name">
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={100}
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="REVA email address" error={add.error?.message}>
            {(control) => (
              <TextInput
                {...control}
                type="email"
                required
                value={email}
                onChange={(event) => {
                  setEmail(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Role">
            {(control) => (
              <Select
                {...control}
                value={role?.id ?? ''}
                options={roles.map((choice) => ({ value: choice.id, label: choice.name }))}
                onChange={(event) => {
                  setRoleId(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        {teaches ? (
          <fieldset className="grid gap-2 text-sm">
            <legend className="mb-2 font-medium text-ink">Batches they teach (optional)</legend>
            {(cohorts.data ?? []).length === 0 ? (
              <p className="text-muted">No batches yet. You can add them to a batch later on the Batches page.</p>
            ) : (
              (cohorts.data ?? []).map((cohort) => (
                <label key={cohort.id} className="flex items-center gap-2">
                  <input
                    type="checkbox"
                    checked={classes.has(cohort.id)}
                    onChange={(event) => {
                      const next = new Set(classes);
                      if (event.target.checked) {
                        next.add(cohort.id);
                      } else {
                        next.delete(cohort.id);
                      }
                      setClasses(next);
                    }}
                  />
                  {cohort.name}
                </label>
              ))
            )}
          </fieldset>
        ) : null}
        <div className="flex justify-end gap-2">
          <Button onClick={onDone} disabled={add.isPending}>
            Cancel
          </Button>
          <Button type="submit" variant="primary" disabled={add.isPending}>
            {add.isPending ? 'Adding' : 'Add person'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}
