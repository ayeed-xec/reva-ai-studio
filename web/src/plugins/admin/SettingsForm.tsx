import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useId, useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { SettingRow } from '../../ui/SettingRow';
import { adminContactQuery } from '../../shell/useRights';
import { useToasts } from '../../ui/toasts';
import { saveSettings, settingsQuery, type AdminSettings } from './api';
import { formatMoment, personName } from './people';
import { useUnsaved } from '../../shell/unsaved';

const title = 'How to reach the AI Lab administrators';

function lastChange({ changed, settings }: AdminSettings): string {
  if (changed === null) {
    return 'Not filled in yet.';
  }
  const note = `Last saved by ${personName(changed.by)} on ${formatMoment(changed.at)}.`;
  return settings.admin_contact === '' ? `Empty, so nothing is shown. ${note}` : note;
}

export function SettingsForm({ view }: { view: AdminSettings }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const hintId = useId();
  const [contact, setContact] = useState(view.settings.admin_contact);
  const entered = contact.trim();
  const edited = entered !== view.settings.admin_contact;
  useUnsaved(edited);
  const save = useMutation({
    mutationFn: () => saveSettings({ ...view.settings, admin_contact: entered }),
    onSuccess: (saved) => {
      queryClient.setQueryData(settingsQuery.queryKey, saved);
      void queryClient.invalidateQueries({ queryKey: adminContactQuery.queryKey });
      showToast(entered === '' ? 'Saved. No help contact is shown now.' : 'Help contact saved. Everyone sees it now.', 'ok');
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  return (
    <Panel title="Help contact">
      <form aria-label="Help contact" onSubmit={submit} className="flex flex-col gap-3">
        <SettingRow
          title={title}
          detail={
            <span id={hintId}>
              An email address or a room, shown on the Help page and at the bottom of other pages. Leave empty to show
              nothing.
            </span>
          }
        >
          <div className="w-full">
            <TextInput
              aria-label={title}
              aria-describedby={hintId}
              maxLength={200}
              placeholder="ailab@example.edu, room 214"
              value={contact}
              onChange={(event) => {
                setContact(event.target.value);
              }}
            />
          </div>
        </SettingRow>
        {save.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {save.error.message}
          </p>
        )}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className={`text-sm ${edited ? 'text-warn' : 'text-muted'}`}>{edited ? 'Not saved yet.' : lastChange(view)}</p>
          <Button type="submit" variant="primary" busy={save.isPending} disabled={!edited}>
            Save help contact
          </Button>
        </div>
      </form>
    </Panel>
  );
}
