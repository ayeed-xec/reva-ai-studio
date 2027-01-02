import { useMutation } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { SettingRow } from '../../ui/SettingRow';
import { useToasts } from '../../ui/toasts';
import { sendTest, type NotificationPreferences } from './api';

function teamsText(channels: readonly string[]) {
  if (channels.length === 0) {
    return 'Not set up on this server.';
  }
  return channels.length === 1 ? `1 channel set up: ${channels.join('')}.` : `${String(channels.length)} channels set up: ${channels.join(', ')}.`;
}

export function DeliveryCard({ saved }: { saved: NotificationPreferences }) {
  const showToast = useToasts((state) => state.show);
  const test = useMutation({
    mutationFn: sendTest,
    onSuccess: (sent) => {
      showToast(
        sent.channel === 'teams'
          ? 'Test sent to your Teams channel. It should appear within a minute.'
          : 'Test sent to your email address. It should arrive within a minute.',
        'ok',
      );
    },
    onError: (error) => {
      showToast(error.message, 'err');
    },
  });
  const muted = saved.channel === 'muted';
  return (
    <Panel
      title="Delivery"
      description={muted ? 'Choose email or Teams and save to send a test.' : undefined}
      actions={
        <Button
          disabled={test.isPending || muted}
          onClick={() => {
            test.mutate();
          }}
        >
          {test.isPending ? 'Sending…' : 'Send me a test'}
        </Button>
      }
    >
      <SettingRow
        title="Email"
        detail={saved.email_ready ? undefined : 'Email is not set up on this server (ask IT to set it up).'}
      >
        {saved.email_ready ? <Pill tone="ok">Working</Pill> : <Pill tone="warn">Not set up</Pill>}
      </SettingRow>
      <SettingRow title="Teams" detail={teamsText(saved.teams_channels)}>
        <Pill tone={saved.teams_channels.length > 0 ? 'ok' : 'neutral'}>
          {saved.teams_channels.length > 0 ? 'Working' : 'Off'}
        </Pill>
      </SettingRow>
    </Panel>
  );
}
