import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { healthWords, serverQuery, type ClusterAction, type ClusterProgramOnServer } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { GpuUseList, ServerState } from './ServerState';

const columns = [
  { header: 'Program', cell: (program: ClusterProgramOnServer) => program.name },
  { header: 'Space', cell: (program: ClusterProgramOnServer) => program.namespace },
  {
    header: 'Status',
    cell: (program: ClusterProgramOnServer) => (
      <Pill tone={healthWords[program.health].tone}>{healthWords[program.health].label}</Pill>
    ),
  },
  { header: 'GPUs', cell: (program: ClusterProgramOnServer) => String(program.gpus), numeric: true },
  {
    header: 'When the server is emptied',
    cell: (program: ClusterProgramOnServer) => (program.moves_when_emptied ? 'Moves off' : 'Stays (system program)'),
  },
];

export default function ServerPage() {
  const { name = '' } = useParams();
  const server = useQuery(serverQuery(name));
  const [change, setChange] = useState<ClusterAction | null>(null);
  const [group, setGroup] = useState('');
  return (
    <>
      <PageHead title={name} subtitle="What runs on this server, and pausing it or moving its work off for maintenance." />
      <ConsoleLinks />
      <QueryStatus query={server} loading="Loading the server" failure="The server could not be loaded">
        {(detail) => (
          <>
            <div className="flex flex-wrap items-center gap-3 text-sm">
              <ServerState server={detail} />
              <span>Group: {detail.group ?? 'No group'}</span>
              <GpuUseList server={detail} />
            </div>
            {change === null ? (
              <Panel title="Maintenance">
                <div className="flex flex-col gap-4">
                  <div className="flex flex-wrap gap-2">
                    {detail.takes_new_work ? (
                      <Button
                        onClick={() => {
                          setChange({ kind: 'cordon', server: name });
                        }}
                      >
                        Pause new work
                      </Button>
                    ) : (
                      <Button
                        onClick={() => {
                          setChange({ kind: 'uncordon', server: name });
                        }}
                      >
                        Allow new work
                      </Button>
                    )}
                    <Button
                      onClick={() => {
                        setChange({ kind: 'drain', server: name });
                      }}
                    >
                      Move all work off
                    </Button>
                  </div>
                  <form
                    aria-label="Change group"
                    className="flex flex-wrap items-end gap-2"
                    onSubmit={(event) => {
                      event.preventDefault();
                      setChange({ kind: 'set_group', server: name, group: group.trim() === '' ? null : group.trim() });
                    }}
                  >
                    <Field label="New group" hint="Such as student or researcher. Leave empty to take the server out of its group.">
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
                    <Button type="submit">Review group change</Button>
                  </form>
                </div>
              </Panel>
            ) : (
              <ChangePanel
                action={change}
                onClose={() => {
                  setChange(null);
                }}
              />
            )}
            <Panel title="Running on this server" flush={detail.running.length > 0}>
              {detail.running.length === 0 ? (
                <EmptyState
                  title="Nothing runs on this server"
                  detail="It is safe to pause it or to change its GPU shares. Open Runbooks for the steps."
                />
              ) : (
                <Table
                  caption={`Programs on ${name}`}
                  columns={columns}
                  rows={detail.running}
                  rowKey={(program) => `${program.namespace}/${program.name}`}
                />
              )}
            </Panel>
          </>
        )}
      </QueryStatus>
    </>
  );
}
