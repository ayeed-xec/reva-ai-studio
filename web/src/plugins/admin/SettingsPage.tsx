import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { settingsQuery } from './api';
import { SettingsForm } from './SettingsForm';

export default function SettingsPage() {
  const settings = useQuery(settingsQuery);
  return (
    <>
      <PageHead
        title="Platform settings"
        subtitle="Limits that apply to everyone. Every change is recorded in the audit log."
      />
      <QueryStatus query={settings} loading="Loading the settings" failure="The settings could not be loaded">
        {(view) => <SettingsForm key={view.changed?.at ?? 'defaults'} view={view} />}
      </QueryStatus>
    </>
  );
}
