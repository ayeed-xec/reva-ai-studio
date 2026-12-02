import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import {
  accessKey,
  createRole,
  deleteRole,
  editRole,
  type AccessCataloguePermission,
  type AccessRole,
  type AccessRoleScope,
} from './api';
import { PermissionPicker } from './PermissionPicker';
import { scopeChoices } from './places';

interface RoleFormProps {
  editing: AccessRole | null;
  roles: readonly AccessRole[];
  catalogue: readonly AccessCataloguePermission[];
  onDone: () => void;
}

const blank = 'blank';

function holders(count: number) {
  return count === 1 ? '1 person holds' : `${String(count)} people hold`;
}

export function RoleForm({ editing, roles, catalogue, onDone }: RoleFormProps) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [name, setName] = useState(editing?.name ?? '');
  const [description, setDescription] = useState(editing?.description ?? '');
  const [scope, setScope] = useState<AccessRoleScope>(editing?.scope ?? 'global');
  const [template, setTemplate] = useState(blank);
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set(editing?.permissions ?? []));
  const scopable = new Set(catalogue.filter((permission) => permission.scopable).map((permission) => permission.key));
  const limited = scope !== 'global';

  function choose(next: ReadonlySet<string>, nextScope: AccessRoleScope) {
    setChosen(new Set([...next].filter((key) => nextScope === 'global' || scopable.has(key))));
  }

  function startFrom(id: string) {
    setTemplate(id);
    const source = roles.find((role) => role.id === id);
    if (source !== undefined) {
      setScope(source.scope);
      choose(new Set(source.permissions), source.scope);
    }
  }

  function changeScope(next: AccessRoleScope) {
    setScope(next);
    choose(chosen, next);
  }

  function toggle(key: string, on: boolean) {
    const next = new Set(chosen);
    if (on) {
      next.add(key);
    } else {
      next.delete(key);
    }
    setChosen(next);
  }

  const save = useMutation({
    mutationFn: () => {
      const permissions = [...chosen].sort();
      return editing === null
        ? createRole({ name, description, scope, permissions })
        : editRole(editing.id, { name, description, permissions });
    },
    onSuccess: async (role) => {
      await queryClient.invalidateQueries({ queryKey: accessKey });
      show(
        editing === null
          ? `Created ${role.name}. Give it to someone from the People tab.`
          : `Saved. ${holders(role.holders)} this role. Their access changes on their next click.`,
        'ok',
      );
      onDone();
    },
  });

  const remove = useMutation({
    mutationFn: () => deleteRole(editing?.id ?? ''),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: accessKey });
      show(`Deleted ${editing?.name ?? 'the role'}.`, 'ok');
      onDone();
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  const failure = save.error ?? remove.error;
  const title = editing === null ? 'New role' : `Edit ${editing.name}`;
  return (
    <Panel title={title}>
      <form aria-label={title} onSubmit={submit} className="flex flex-col gap-4">
        <div className="grid gap-3 md:grid-cols-2">
          <Field label="Role name">
            {(control) => (
              <TextInput
                {...control}
                required
                placeholder="Lab assistant"
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="What is it for?" hint="One line that other administrators will read.">
            {(control) => (
              <TextArea
                {...control}
                rows={2}
                value={description}
                onChange={(event) => {
                  setDescription(event.target.value);
                }}
              />
            )}
          </Field>
          {editing === null ? (
            <>
              <Field label="Applies to">
                {(control) => (
                  <Select
                    {...control}
                    options={scopeChoices}
                    value={scope}
                    onChange={(event) => {
                      changeScope(event.target.value as AccessRoleScope);
                    }}
                  />
                )}
              </Field>
              <Field label="Start from" hint="Copies what an existing role can do. You can change the choices below.">
                {(control) => (
                  <Select
                    {...control}
                    options={[
                      { value: blank, label: 'Nothing: choose everything myself' },
                      ...roles.map((role) => ({ value: role.id, label: role.name })),
                    ]}
                    value={template}
                    onChange={(event) => {
                      startFrom(event.target.value);
                    }}
                  />
                )}
              </Field>
            </>
          ) : null}
        </div>
        <PermissionPicker catalogue={catalogue} chosen={chosen} limitedToOnePlace={limited} onToggle={toggle} />
        {failure === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {failure.message}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={save.isPending}>
            {editing === null ? 'Create role' : 'Save changes'}
          </Button>
          <Button onClick={onDone}>Cancel</Button>
          {editing === null ? null : (
            <Button
              disabled={remove.isPending}
              onClick={() => {
                remove.mutate();
              }}
            >
              Delete role
            </Button>
          )}
        </div>
      </form>
    </Panel>
  );
}
