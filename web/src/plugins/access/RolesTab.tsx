import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { catalogueQuery, rolesQuery, type AccessRole } from './api';
import { appliesTo } from './places';
import { RoleForm } from './RoleForm';

type Form = { kind: 'closed' } | { kind: 'new' } | { kind: 'edit'; role: AccessRole };

export function RolesTab({ editable }: { editable: boolean }) {
  const roles = useQuery(rolesQuery);
  const catalogue = useQuery(catalogueQuery);
  const [form, setForm] = useState<Form>({ kind: 'closed' });
  const close = () => {
    setForm({ kind: 'closed' });
  };
  return (
    <QueryStatus query={roles} loading="Loading the roles" failure="The roles could not be loaded">
      {(all) => (
        <div className="flex flex-col gap-4">
          <Panel
            title="Roles"
            flush
            actions={
              editable ? (
                <Button
                  variant="primary"
                  onClick={() => {
                    setForm({ kind: 'new' });
                  }}
                >
                  New role
                </Button>
              ) : null
            }
          >
            {all.length === 0 ? (
              <EmptyState
                title="No roles yet"
                detail="A role is a named set of things a person may do. Create one, then give it to people."
              />
            ) : (
              <Table
                caption="Roles"
                rows={all}
                rowKey={(role) => role.id}
                columns={[
                  {
                    header: 'Role',
                    cell: (role) => (
                      <span className="flex flex-wrap items-center gap-2">
                        {role.name}
                        {role.builtin ? <Pill tone="info">Built in</Pill> : null}
                      </span>
                    ),
                  },
                  { header: 'What it is for', cell: (role) => (role.description === '' ? '—' : role.description) },
                  { header: 'Applies to', cell: (role) => appliesTo(role.scope) },
                  { header: 'People', numeric: true, cell: (role) => String(role.holders) },
                  {
                    header: 'Change',
                    cell: (role) =>
                      role.builtin ? (
                        'Locked'
                      ) : !editable ? (
                        '—'
                      ) : (
                        <Button
                          aria-label={`Edit ${role.name}`}
                          onClick={() => {
                            setForm({ kind: 'edit', role });
                          }}
                        >
                          Edit
                        </Button>
                      ),
                  },
                ]}
              />
            )}
          </Panel>
          {form.kind === 'closed' ? null : (
            <QueryStatus query={catalogue} loading="Loading the choices" failure="The choices could not be loaded">
              {(permissions) => (
                <RoleForm
                  key={form.kind === 'edit' ? form.role.id : 'new'}
                  editing={form.kind === 'edit' ? form.role : null}
                  roles={all}
                  catalogue={permissions}
                  onDone={close}
                />
              )}
            </QueryStatus>
          )}
        </div>
      )}
    </QueryStatus>
  );
}
