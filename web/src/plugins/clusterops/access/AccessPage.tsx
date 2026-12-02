import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, Select, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import {
  peopleQuery,
  roleDefinitionsQuery,
  type ClusterAccessPerson,
  type ClusterAction,
  type ClusterProjectRole,
  type ClusterRoleChoice,
} from '../api';
import { ConsoleLinks } from '../ConsoleLinks';

function accessWords(person: ClusterAccessPerson) {
  const words = [...person.roles.map((role) => role.plain), ...person.extra_access, ...person.other_roles];
  return words.length === 0 ? 'No access yet' : words.join('. ');
}

function keyWords(person: ClusterAccessPerson) {
  if (!person.key.present) {
    return 'No access key';
  }
  return person.key.last_used === null
    ? 'Access key present, never used'
    : `Access key present, last used ${person.key.last_used}`;
}

function RoleForm({
  people,
  roles,
  onChange,
}: {
  people: readonly ClusterAccessPerson[];
  roles: readonly ClusterRoleChoice[];
  onChange: (action: ClusterAction) => void;
}) {
  const [username, setUsername] = useState('');
  const [role, setRole] = useState<ClusterProjectRole | ''>('');
  const chosenUser = username === '' ? (people[0]?.username ?? '') : username;
  const chosenRole = role === '' ? roles[0]?.role : role;
  const choose = (kind: 'assign_role' | 'remove_role') => {
    if (chosenUser !== '' && chosenRole !== undefined) {
      onChange({ kind, username: chosenUser, role: chosenRole });
    }
  };
  return (
    <form
      aria-label="Change a role"
      className="flex flex-wrap items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
      }}
    >
      <Field label="Person">
        {(control) => (
          <Select
            {...control}
            value={chosenUser}
            onChange={(event) => {
              setUsername(event.target.value);
            }}
            options={people.map((person) => ({ value: person.username, label: person.display_name || person.username }))}
          />
        )}
      </Field>
      <Field label="Role">
        {(control) => (
          <Select
            {...control}
            value={chosenRole ?? ''}
            onChange={(event) => {
              setRole(event.target.value as ClusterProjectRole);
            }}
            options={roles.map((choice) => ({ value: choice.role, label: choice.plain }))}
          />
        )}
      </Field>
      <Button
        onClick={() => {
          choose('assign_role');
        }}
      >
        Review giving this role
      </Button>
      <Button
        onClick={() => {
          choose('remove_role');
        }}
      >
        Review removing this role
      </Button>
    </form>
  );
}

function AddPersonForm({ onChange }: { onChange: (action: ClusterAction) => void }) {
  const [username, setUsername] = useState('');
  const [name, setName] = useState('');
  return (
    <form
      aria-label="Add a person"
      className="flex flex-wrap items-end gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        onChange({ kind: 'add_user', username: username.trim(), display_name: name.trim() });
      }}
    >
      <Field label="Username" hint="The name they sign in with.">
        {(control) => (
          <TextInput
            {...control}
            value={username}
            onChange={(event) => {
              setUsername(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="Full name">
        {(control) => (
          <TextInput
            {...control}
            value={name}
            onChange={(event) => {
              setName(event.target.value);
            }}
          />
        )}
      </Field>
      <Button type="submit">Review new person</Button>
    </form>
  );
}

export default function AccessPage() {
  const people = useQuery(peopleQuery);
  const definitions = useQuery(roleDefinitionsQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const columns = [
    {
      header: 'Person',
      cell: (person: ClusterAccessPerson) => (
        <span className="flex flex-wrap items-center gap-2">
          {person.display_name === '' ? person.username : `${person.display_name} (${person.username})`}
          {person.active ? null : <Pill tone="warn">Deactivated</Pill>}
        </span>
      ),
    },
    { header: 'What they can do', cell: accessWords },
    { header: 'Access key', cell: keyWords },
    {
      header: 'Actions',
      cell: (person: ClusterAccessPerson) =>
        person.active ? (
          <Button
            onClick={() => {
              setChange({ kind: 'deactivate_user', username: person.username });
            }}
          >
            Deactivate
          </Button>
        ) : (
          'Deactivated'
        ),
    },
  ];
  return (
    <>
      <PageHead
        title="People and access"
        subtitle="Who can sign in, what each person can use, and whether they have an access key. Keys and temporary passwords are never shown here."
      />
      <ConsoleLinks />
      <QueryStatus query={people} loading="Loading the people" failure="The people could not be loaded">
        {(list) =>
          change === null ? (
            <div className="flex flex-col gap-4">
              {list.people.length === 0 ? (
                <EmptyState title="No people yet" detail="Add the first person below." />
              ) : (
                <Table caption="People" columns={columns} rows={list.people} rowKey={(person) => person.id} />
              )}
              <Panel title="Give or remove a role">
                <RoleForm people={list.people} roles={list.roles} onChange={setChange} />
              </Panel>
              <Panel title="Add a person">
                <div className="flex flex-col gap-2">
                  <AddPersonForm onChange={setChange} />
                  <p className="text-sm text-muted">
                    The new person has no password. Share their first sign-in details only through the approved secure
                    channel; the steps are in the <Link to="/clusterops/runbooks">runbooks</Link>.
                  </p>
                </div>
              </Panel>
              <Panel title="Access keys">
                <p className="text-sm text-text">
                  Each person makes their own key on the Account and API Keys page in Rancher. The studio never creates,
                  shows or stores a key. The runbooks list the steps for a new key and for sharing a temporary password.
                </p>
              </Panel>
            </div>
          ) : (
            <ChangePanel
              action={change}
              onClose={() => {
                setChange(null);
              }}
            />
          )
        }
      </QueryStatus>
      <QueryStatus query={definitions} loading="Loading the role definitions" failure="The roles could not be loaded">
        {(known) => (
          <Panel title="What each role means (read only)">
            <p className="mb-2 text-sm font-medium text-warn">{known.warning}</p>
            <ul className="list-disc pl-5 text-sm text-text">
              {known.roles.map((role) => (
                <li key={role.id}>
                  {role.plain ?? role.name}
                  {role.built_in ? ' (built in)' : ''}
                </li>
              ))}
            </ul>
          </Panel>
        )}
      </QueryStatus>
    </>
  );
}
