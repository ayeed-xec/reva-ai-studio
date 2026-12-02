import { useQuery } from '@tanstack/react-query';
import { personaLabels } from '../../shell/persona';
import { QueryStatus } from '../../shell/QueryStatus';
import { Panel } from '../../ui/Panel';
import { Table, type Column } from '../../ui/Table';
import { rolesQuery, type Role } from './api';

function grantColumns(roles: readonly Role[]): Column<string>[] {
  return [
    { header: 'Permission', cell: (permission) => <span className="font-mono">{permission}</span> },
    ...roles.map((role) => ({
      header: personaLabels[role.persona],
      cell: (permission: string) =>
        role.permissions.includes(permission) ? (
          <span className="font-medium text-ok">Yes</span>
        ) : (
          <span className="text-muted">No</span>
        ),
    })),
  ];
}

export function RolesPanel() {
  const roles = useQuery(rolesQuery);
  return (
    <Panel title="What each role can do" flush>
      <div className="flex flex-col gap-3 p-4">
        <p className="text-sm text-muted">
          A person&apos;s role comes from their REVA single sign-on group. To change someone&apos;s role, move them to
          another group in REVA&apos;s directory; the change applies at their next sign-in.
        </p>
        <QueryStatus query={roles} loading="Loading the roles" failure="The roles could not be loaded">
          {(list) => (
            <Table
              caption="Permissions by role"
              rows={[...new Set(list.flatMap((role) => role.permissions))].sort()}
              rowKey={(permission) => permission}
              columns={grantColumns(list)}
            />
          )}
        </QueryStatus>
      </div>
    </Panel>
  );
}
