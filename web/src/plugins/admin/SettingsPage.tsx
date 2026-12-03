import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { settingsQuery } from './api';
import { SettingsForm } from './SettingsForm';

export default function SettingsPage() {
  const settings = useQuery(settingsQuery);
  const rights = useRights();
  return (
    <>
      <PageHead
        title="Platform settings"
        subtitle="Limits that apply to everyone. Every change is recorded in the audit log."
      />
      <QueryStatus query={settings} loading="Loading the settings" failure="The settings could not be loaded">
        {(view) => <SettingsForm key={view.changed?.at ?? 'defaults'} view={view} />}
      </QueryStatus>
      {rights.everywhere('roles.view') ? (
        <div className="mt-4">
          <Panel title="Advanced">
            <p className="mb-3 text-sm text-muted">
              Role permissions decide what each role may do. You rarely need to change them; to give someone a role,
              use People.
            </p>
            <ButtonLink to="/admin/access">Open role permissions</ButtonLink>
          </Panel>
        </div>
      ) : null}
    </>
  );
}
