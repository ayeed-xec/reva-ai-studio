import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { settingsQuery } from './api';
import { SettingsForm } from './SettingsForm';

export default function SettingsPage() {
  const settings = useQuery(settingsQuery);
  return (
    <>
      <PageHead title="General" subtitle="Who people contact when they need help." />
      <QueryStatus query={settings} loading="Loading the settings" failure="The settings could not be loaded">
        {(view) => <SettingsForm key={view.changed?.at ?? 'defaults'} view={view} />}
      </QueryStatus>
    </>
  );
}
