import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, TextArea, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import {
  healthWords,
  sessionSettingsQuery,
  sessionsQuery,
  type ClusterAction,
  type ClusterSession,
  type ClusterSetting,
} from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';
import { CapacityPanel } from './CapacityPanel';

function hintOf(setting: ClusterSetting) {
  const note = setting.note ?? '';
  const hint = setting.high_risk ? `Can interrupt work in progress. ${note}`.trim() : note;
  return hint === '' ? {} : { hint };
}

function SettingsEditor({
  settings,
  onChange,
}: {
  settings: readonly ClusterSetting[];
  onChange: (action: ClusterAction) => void;
}) {
  const [edits, setEdits] = useState<Record<string, string>>({});
  const valueOf = (setting: ClusterSetting) => edits[setting.name] ?? setting.value;
  const changed = settings.filter((setting) => setting.can_change && valueOf(setting) !== setting.value);
  return (
    <form
      aria-label="Session settings"
      className="flex flex-col gap-6"
      onSubmit={(event) => {
        event.preventDefault();
        onChange({
          kind: 'edit_session_settings',
          changes: Object.fromEntries(changed.map((setting) => [setting.name, valueOf(setting)])),
        });
      }}
    >
      <div className="grid gap-x-8 gap-y-5 md:grid-cols-2">
        {settings.map((setting) => (
          <Field key={setting.name} label={setting.name} {...hintOf(setting)}>
            {(control) => (
              <TextInput
                {...control}
                value={valueOf(setting)}
                disabled={!setting.can_change}
                onChange={(event) => {
                  setEdits({ ...edits, [setting.name]: event.target.value });
                }}
              />
            )}
          </Field>
        ))}
      </div>
      <div className="flex justify-end">
        <Button type="submit" disabled={changed.length === 0}>
          Review the new settings
        </Button>
      </div>
    </form>
  );
}

function TemplateEditor({
  template,
  note,
  onChange,
}: {
  template: string;
  note: string;
  onChange: (action: ClusterAction) => void;
}) {
  const [text, setText] = useState(template);
  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm text-muted">{note}</p>
      <details className="text-sm">
        <summary className="cursor-pointer text-muted">
          Edit the template (advanced, can interrupt work in progress)
        </summary>
        <div className="mt-4 flex flex-col gap-3">
          <Field label="Session template">
            {(control) => (
              <TextArea
                {...control}
                value={text}
                onChange={(event) => {
                  setText(event.target.value);
                }}
              />
            )}
          </Field>
          <div className="flex justify-end">
            <Button
              disabled={text === template}
              onClick={() => {
                onChange({ kind: 'edit_session_template', pod_yaml: text });
              }}
            >
              Review the template change
            </Button>
          </div>
        </div>
      </details>
    </div>
  );
}

function SessionRow({ session, onChange }: { session: ClusterSession; onChange: (action: ClusterAction) => void }) {
  return (
    <Row
      title={session.user}
      {...(session.home_folder === null ? {} : { code: session.home_folder })}
      note={session.home_folder === null ? 'No home folder' : undefined}
      status={<Pill tone={healthWords[session.health].tone}>{session.state}</Pill>}
      facts={
        <>
          <span className="block text-text">
            {session.gpu_label === null
              ? `GPU shares: ${String(session.gpu_shares)}`
              : `${session.gpu_label}: ${String(session.gpu_shares)}`}
          </span>
          {session.age === null ? 'Not started' : `Running for ${session.age}`}
        </>
      }
      actions={
        <>
          <Button
            size="sm"
            onClick={() => {
              onChange({ kind: 'restart_session', user: session.user });
            }}
          >
            Restart
          </Button>
          <Button
            size="sm"
            onClick={() => {
              onChange({ kind: 'stop_session', user: session.user, force: false });
            }}
          >
            Stop
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              onChange({ kind: 'stop_session', user: session.user, force: true });
            }}
          >
            Stop now
          </Button>
        </>
      }
    />
  );
}

export default function SessionsPage() {
  const sessions = useQuery(sessionsQuery);
  const settings = useQuery(sessionSettingsQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  return (
    <>
      <PageHead
        title="Fine-tuning sessions"
        subtitle="Each researcher has their own session. Passwords are never shown."
      />
      <ConsoleLinks />
      {change === null ? (
        <>
          <QueryStatus query={sessions} loading="Loading the sessions" failure="The sessions could not be loaded">
            {(list) => (
              <>
                {list.sessions.length === 0 ? (
                  <EmptyState
                    title="No sessions are running"
                    detail="A session starts when a researcher's booking begins. The runbooks explain how to start one by hand."
                  />
                ) : (
                  <Rows label="Fine-tuning sessions">
                    {list.sessions.map((session) => (
                      <SessionRow key={session.user} session={session} onChange={setChange} />
                    ))}
                  </Rows>
                )}
                <Panel title="How a researcher connects">
                  <p className="mb-4 text-sm text-text">
                    Address: <span className="font-mono">{list.connect.host}</span>, port{' '}
                    <span className="font-mono">{String(list.connect.port)}</span>
                  </p>
                  <ol className="flex list-decimal flex-col gap-1 pl-5 text-sm text-text">
                    {list.connect.steps.map((step) => (
                      <li key={step}>{step}</li>
                    ))}
                  </ol>
                </Panel>
              </>
            )}
          </QueryStatus>
          <CapacityPanel />
          <QueryStatus query={settings} loading="Loading the settings" failure="The settings could not be loaded">
            {(current) => (
              <>
                <Panel title="Session settings">
                  <SettingsEditor settings={current.settings} onChange={setChange} />
                </Panel>
                <Panel title="Session template">
                  <TemplateEditor template={current.template ?? ''} note={current.template_note} onChange={setChange} />
                </Panel>
              </>
            )}
          </QueryStatus>
        </>
      ) : (
        <ChangePanel
          action={change}
          onClose={() => {
            setChange(null);
          }}
        />
      )}
    </>
  );
}
