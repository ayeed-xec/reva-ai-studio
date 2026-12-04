import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, TextArea, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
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
import { CapacityPanel } from './CapacityPanel';

function hintOf(setting: ClusterSetting) {
  const note = setting.note ?? '';
  return setting.high_risk ? `Can interrupt work in progress. ${note}`.trim() : note;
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
      className="flex flex-col gap-3"
      onSubmit={(event) => {
        event.preventDefault();
        onChange({
          kind: 'edit_session_settings',
          changes: Object.fromEntries(changed.map((setting) => [setting.name, valueOf(setting)])),
        });
      }}
    >
      <div className="grid gap-3 md:grid-cols-2">
        {settings.map((setting) => (
          <Field key={setting.name} label={setting.name} hint={hintOf(setting)}>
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
      <div>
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
        <div className="mt-2 flex flex-col gap-2">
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
          <div>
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

export default function SessionsPage() {
  const sessions = useQuery(sessionsQuery);
  const settings = useQuery(sessionSettingsQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const columns = [
    { header: 'Researcher', cell: (session: ClusterSession) => session.user },
    {
      header: 'State',
      cell: (session: ClusterSession) => <Pill tone={healthWords[session.health].tone}>{session.state}</Pill>,
    },
    {
      header: 'GPU share',
      cell: (session: ClusterSession) =>
        session.gpu_label === null ? String(session.gpu_shares) : `${String(session.gpu_shares)} (${session.gpu_label})`,
    },
    { header: 'Running for', cell: (session: ClusterSession) => session.age ?? 'Not started' },
    { header: 'Home folder', cell: (session: ClusterSession) => session.home_folder ?? 'None' },
    {
      header: 'Actions',
      cell: (session: ClusterSession) => (
        <span className="flex flex-wrap gap-2">
          <Button
            onClick={() => {
              setChange({ kind: 'restart_session', user: session.user });
            }}
          >
            Restart
          </Button>
          <Button
            onClick={() => {
              setChange({ kind: 'stop_session', user: session.user, force: false });
            }}
          >
            Stop
          </Button>
          <Button
            onClick={() => {
              setChange({ kind: 'stop_session', user: session.user, force: true });
            }}
          >
            Stop now
          </Button>
        </span>
      ),
    },
  ];
  return (
    <>
      <PageHead
        title="Fine-tuning sessions"
        subtitle="Each researcher's own session, how much GPU it holds and how to connect to it. Passwords are never shown."
      />
      <ConsoleLinks />
      {change === null ? (
        <div className="flex flex-col gap-4">
          <CapacityPanel />
          <QueryStatus query={sessions} loading="Loading the sessions" failure="The sessions could not be loaded">
            {(list) => (
              <>
                {list.sessions.length === 0 ? (
                  <EmptyState
                    title="No sessions are running"
                    detail="A session starts when a researcher's booking begins. The runbooks explain how to start one by hand."
                  />
                ) : (
                  <Table
                    caption="Fine-tuning sessions"
                    columns={columns}
                    rows={list.sessions}
                    rowKey={(session) => session.user}
                  />
                )}
                <Panel title="How a researcher connects">
                  <p className="mb-2 text-sm text-text">
                    Address: {list.connect.host}, port {String(list.connect.port)}
                  </p>
                  <ol className="list-decimal pl-5 text-sm text-text">
                    {list.connect.steps.map((step) => (
                      <li key={step}>{step}</li>
                    ))}
                  </ol>
                </Panel>
              </>
            )}
          </QueryStatus>
          <QueryStatus query={settings} loading="Loading the settings" failure="The settings could not be loaded">
            {(current) => (
              <>
                <Panel title="Session settings">
                  <SettingsEditor settings={current.settings} onChange={setChange} />
                </Panel>
                <Panel title="Session template (read only)">
                  <TemplateEditor template={current.template ?? ''} note={current.template_note} onChange={setChange} />
                </Panel>
              </>
            )}
          </QueryStatus>
        </div>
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
