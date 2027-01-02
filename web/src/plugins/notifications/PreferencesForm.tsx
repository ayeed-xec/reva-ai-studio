import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { SettingRow } from '../../ui/SettingRow';
import type { NotificationChannel, NotificationPreferences, PreferencesChoice } from './api';
import { browserOffsetMinutes, clockTime, minuteOfDay, utcOffsetLabel } from './clock';

interface PreferencesFormProps {
  saved: NotificationPreferences;
  saving: boolean;
  failure: string | undefined;
  onSave: (choice: PreferencesChoice) => void;
}

const channelLabels: Record<NotificationChannel, string> = {
  email: 'Email',
  teams: 'A Microsoft Teams channel',
  muted: 'Nowhere, I do not want notifications',
};

type QuietHoursChoice = PreferencesChoice['quiet_hours'] | 'incomplete';

function quietHoursFrom(from: string, until: string): QuietHoursChoice {
  if (from === '' && until === '') {
    return null;
  }
  const fromMinute = minuteOfDay(from);
  const untilMinute = minuteOfDay(until);
  if (fromMinute === undefined || untilMinute === undefined) {
    return 'incomplete';
  }
  return { from_minute: fromMinute, until_minute: untilMinute };
}

export function PreferencesForm({ saved, saving, failure, onSave }: PreferencesFormProps) {
  const [channel, setChannel] = useState<NotificationChannel>(saved.channel);
  const [teamsChannel, setTeamsChannel] = useState(saved.teams_channel ?? saved.teams_channels[0] ?? '');
  const [quietFrom, setQuietFrom] = useState(
    saved.quiet_hours === null ? '' : clockTime(saved.quiet_hours.from_minute),
  );
  const [quietUntil, setQuietUntil] = useState(
    saved.quiet_hours === null ? '' : clockTime(saved.quiet_hours.until_minute),
  );
  const [quietProblem, setQuietProblem] = useState<string | undefined>(undefined);
  const offset = browserOffsetMinutes();
  const channelOptions = (['email', 'teams', 'muted'] as const)
    .filter((value) => value !== 'teams' || saved.teams_channels.length > 0)
    .map((value) => ({ value, label: channelLabels[value] }));

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const quietHours = quietHoursFrom(quietFrom, quietUntil);
    if (quietHours === 'incomplete') {
      setQuietProblem('Give both times, or clear both to turn quiet hours off.');
      return;
    }
    setQuietProblem(undefined);
    onSave({
      channel,
      teams_channel: channel === 'teams' ? teamsChannel : null,
      quiet_hours: quietHours,
      utc_offset_minutes: offset,
    });
  }

  return (
    <form aria-label="Notification settings" onSubmit={submit} className="flex flex-col">
      <SettingRow title="Send my notifications to">
        <div className="w-full">
          <Select
            aria-label="Send my notifications to"
            options={channelOptions}
            value={channel}
            onChange={(event) => {
              const chosen = channelOptions.find((option) => option.value === event.target.value);
              if (chosen !== undefined) {
                setChannel(chosen.value);
              }
            }}
          />
        </div>
      </SettingRow>
      {channel === 'teams' ? (
        <SettingRow title="Teams channel" detail="Everyone in the channel sees what is posted there.">
          <div className="w-full">
            <Select
              aria-label="Teams channel"
              options={saved.teams_channels.map((name) => ({ value: name, label: name }))}
              value={teamsChannel}
              onChange={(event) => {
                setTeamsChannel(event.target.value);
              }}
            />
          </div>
        </SettingRow>
      ) : null}
      <SettingRow
        title="Quiet hours"
        detail={`Notifications are held until quiet hours end. Times are in your time zone, ${utcOffsetLabel(offset)}. Leave both empty to receive them at any time.`}
      >
        <fieldset className="grid w-full grid-cols-2 items-start gap-3">
          <legend className="sr-only">Quiet hours</legend>
          <Field label="Quiet from">
            {(control) => (
              <TextInput
                {...control}
                type="time"
                value={quietFrom}
                onChange={(event) => {
                  setQuietFrom(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Quiet until" error={quietProblem}>
            {(control) => (
              <TextInput
                {...control}
                type="time"
                value={quietUntil}
                onChange={(event) => {
                  setQuietUntil(event.target.value);
                }}
              />
            )}
          </Field>
        </fieldset>
      </SettingRow>
      {failure === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure}
        </p>
      )}
      <div className="flex justify-end pt-3">
        <Button type="submit" variant="primary" disabled={saving}>
          {saving ? 'Saving' : 'Save notification settings'}
        </Button>
      </div>
    </form>
  );
}
