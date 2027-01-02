import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { EmptyState } from '../../ui/states';
import { catalogueQuery, peopleQuery, rolesQuery, type AccessRole } from './api';
import { RoleForm } from './RoleForm';
import { RoleRow } from './RoleRow';

export type RoleEditor = { kind: 'closed' } | { kind: 'new' } | { kind: 'edit'; role: AccessRole };

interface RolesTabProps {
  editable: boolean;
  editor: RoleEditor;
  onEditor: (editor: RoleEditor) => void;
  onTouched: () => void;
}

export function RolesTab({ editable, editor, onEditor, onTouched }: RolesTabProps) {
  const roles = useQuery(rolesQuery);
  const catalogue = useQuery(catalogueQuery);
  const people = useQuery(peopleQuery).data;
  const [open, setOpen] = useState<string | null>(null);
  return (
    <QueryStatus query={roles} loading="Loading the roles" failure="The roles could not be loaded">
      {(all) => {
        if (editor.kind !== 'closed') {
          return (
            <QueryStatus query={catalogue} loading="Loading the choices" failure="The choices could not be loaded">
              {(permissions) => (
                <RoleForm
                  key={editor.kind === 'edit' ? editor.role.id : 'new'}
                  editing={editor.kind === 'edit' ? editor.role : null}
                  roles={all}
                  catalogue={permissions}
                  onTouched={onTouched}
                  onDone={() => {
                    onEditor({ kind: 'closed' });
                  }}
                />
              )}
            </QueryStatus>
          );
        }
        if (all.length === 0) {
          return (
            <EmptyState
              title="No roles yet"
              detail="A role is a named set of things a person may do. Create one, then give it to people."
            />
          );
        }
        return (
          <ul aria-label="Roles" className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell">
            {all.map((role) => (
              <RoleRow
                key={role.id}
                role={role}
                people={
                  people?.filter((person) => person.assignments.some((held) => held.role.id === role.id)).length
                }
                editable={editable}
                open={open === role.id}
                onToggle={() => {
                  setOpen(open === role.id ? null : role.id);
                }}
                onEdit={() => {
                  onEditor({ kind: 'edit', role });
                }}
              />
            ))}
          </ul>
        );
      }}
    </QueryStatus>
  );
}
