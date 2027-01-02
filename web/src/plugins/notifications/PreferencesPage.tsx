import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { preferencesQuery, savePreferences, type NotificationPreferences } from './api';
import { clockTime } from './clock';
import { DeliveryCard } from './DeliveryCard';
import { PreferencesForm } from './PreferencesForm';

function confirmation(saved: NotificationPreferences) {
  if (saved.channel === 'muted') {
    return 'Saved. You will not receive notifications.';
  }
  const destination =
    saved.channel === 'teams' ? `the Teams channel ${saved.teams_channel ?? ''}` : 'your email address';
  const held =
    saved.quiet_hours === null
      ? ''
      : `, held from ${clockTime(saved.quiet_hours.from_minute)} to ${clockTime(saved.quiet_hours.until_minute)}`;
  return `Saved. Notifications go to ${destination}${held}.`;
}

export default function PreferencesPage() {
  const preferences = useQuery(preferencesQuery);
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const save = useMutation({
    mutationFn: savePreferences,
    onSuccess: (saved) => {
      queryClient.setQueryData(preferencesQuery.queryKey, saved);
      showToast(confirmation(saved), 'ok');
    },
  });

  return (
    <>
      <PageHead
        title="My notifications"
        subtitle="Where messages reach you, and when they are held back."
      />
      <QueryStatus
        query={preferences}
        loading="Loading your notification settings"
        failure="Your notification settings could not be loaded"
      >
        {(saved) => (
          <div className="flex flex-col gap-6">
            <Panel title="Where and when">
              <PreferencesForm
                key={JSON.stringify(saved)}
                saved={saved}
                saving={save.isPending}
                failure={save.error?.message}
                onSave={(choice) => {
                  save.mutate(choice);
                }}
              />
            </Panel>
            <DeliveryCard saved={saved} />
          </div>
        )}
      </QueryStatus>
    </>
  );
}
