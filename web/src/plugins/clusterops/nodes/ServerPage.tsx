import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button, ButtonLink } from '../../../ui/Button';
import { Field, TextInput } from '../../../ui/Field';
import { Kpi, KpiRow } from '../../../ui/Kpi';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { SettingRow } from '../../../ui/SettingRow';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { healthWords, serverQuery, type ClusterAction, type ClusterProgramOnServer, type ClusterServer } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Notice } from '../Notice';
import { Row, Rows } from '../Rows';
import { ServerState } from './ServerState';

function Facts({ server }: { server: ClusterServer }) {
  return (
    <>
      {server.ready ? null : (
        <Notice tone="err">This server is not answering. Open Alerts to see what the cluster reports.</Notice>
      )}
      {server.warnings.length === 0 ? null : <Notice tone="warn">{server.warnings.join(', ')}</Notice>}
      <KpiRow>
        <Kpi label="Group" value={server.group ?? 'No group'} />
        <Kpi label="Programs" value={String(server.programs)} />
        {server.gpus.length === 0 ? <Kpi label="GPUs" value="None" /> : null}
        {server.gpus.map((gpu) => (
          <Kpi
            key={gpu.resource}
            label={`${gpu.label} in use`}
            value={`${String(gpu.in_use)} of ${String(gpu.total)}`}
            progress={gpu.total === 0 ? undefined : { value: gpu.in_use, max: gpu.total }}
          />
        ))}
      </KpiRow>
    </>
  );
}

function Maintenance({ server, onChange }: { server: ClusterServer; onChange: (action: ClusterAction) => void }) {
  const [group, setGroup] = useState('');
  const { name } = server;
  return (
    <Panel title="Maintenance">
      <div className="divide-y divide-line/70">
        <SettingRow title="New work" detail="Pausing leaves what already runs here in place.">
          <div className="flex flex-wrap items-center gap-3">
            <ServerState server={server} />
            <Button
              onClick={() => {
                onChange({ kind: server.takes_new_work ? 'cordon' : 'uncordon', server: name });
              }}
            >
              {server.takes_new_work ? 'Pause new work' : 'Allow new work'}
            </Button>
          </div>
        </SettingRow>
        <SettingRow title="Empty the server" detail="For maintenance. You see what moves before you confirm.">
          <Button
            onClick={() => {
              onChange({ kind: 'drain', server: name });
            }}
          >
            Move all work off
          </Button>
        </SettingRow>
        <SettingRow
          title="Group"
          detail="Such as student or researcher. Leave empty to take the server out of its group."
        >
          <form
            aria-label="Change group"
            className="flex w-full flex-col gap-3 md:items-end"
            onSubmit={(event) => {
              event.preventDefault();
              onChange({ kind: 'set_group', server: name, group: group.trim() === '' ? null : group.trim() });
            }}
          >
            <div className="w-full">
              <Field label="New group">
                {(control) => (
                  <TextInput
                    {...control}
                    value={group}
                    onChange={(event) => {
                      setGroup(event.target.value);
                    }}
                  />
                )}
              </Field>
            </div>
            <Button type="submit">Review group change</Button>
          </form>
        </SettingRow>
      </div>
    </Panel>
  );
}

function gpuCount(count: number) {
  return count === 0 ? 'No GPU' : count === 1 ? '1 GPU' : `${String(count)} GPUs`;
}

function ProgramRow({ program }: { program: ClusterProgramOnServer }) {
  return (
    <Row
      title={<span className="font-mono text-sm break-all">{program.name}</span>}
      note={`In the ${program.namespace} space`}
      status={<Pill tone={healthWords[program.health].tone}>{healthWords[program.health].label}</Pill>}
      facts={
        <>
          <span className="block text-text">{gpuCount(program.gpus)}</span>
          {program.moves_when_emptied ? 'Moves off when emptied' : 'Stays when emptied (system program)'}
        </>
      }
    />
  );
}

export default function ServerPage() {
  const { name = '' } = useParams();
  const server = useQuery(serverQuery(name));
  const [change, setChange] = useState<ClusterAction | null>(null);
  return (
    <>
      <PageHead title={name} actions={<ButtonLink to="/clusterops/servers">Back to all servers</ButtonLink>} />
      <ConsoleLinks />
      <QueryStatus query={server} loading="Loading the server" failure="The server could not be loaded">
        {(detail) => (
          <>
            {change === null ? null : (
              <ChangePanel
                action={change}
                onClose={() => {
                  setChange(null);
                }}
              />
            )}
            <Facts server={detail} />
            {change === null ? <Maintenance server={detail} onChange={setChange} /> : null}
            {detail.running.length === 0 ? (
              <EmptyState
                title="Nothing runs on this server"
                detail="It is safe to pause it or to change its GPU shares. Open Runbooks for the steps."
                action={<ButtonLink to="/clusterops/runbooks">Open the runbooks</ButtonLink>}
              />
            ) : (
              <Panel title="Running on this server" flush>
                <Rows label={`Programs on ${name}`}>
                  {detail.running.map((program) => (
                    <ProgramRow key={`${program.namespace}/${program.name}`} program={program} />
                  ))}
                </Rows>
              </Panel>
            )}
          </>
        )}
      </QueryStatus>
    </>
  );
}
