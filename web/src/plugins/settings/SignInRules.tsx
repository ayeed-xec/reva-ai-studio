import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Button } from "../../ui/Button";
import { ConfirmButton, ConfirmDialog } from "../../ui/Dialog";
import { Field, Select, TextArea, TextInput } from "../../ui/Field";
import { Panel } from "../../ui/Panel";
import { Table, type Column } from "../../ui/Table";
import { useToasts } from "../../ui/toasts";
import {
  mapSignInGroup,
  saveSignInRules,
  signInQuery,
  unmapSignInGroup,
  type SignInGroupRole,
  type SignInRules,
  type SignInSettingsView,
} from "./api";

function useSaved(message: string) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  return (saved: SignInSettingsView) => {
    queryClient.setQueryData(signInQuery.queryKey, saved);
    showToast(message, "ok");
  };
}

function roleOptions(rules: SignInRules, chosen: string) {
  const options = rules.roles.map((role) => ({
    value: role.key,
    label: role.name,
  }));
  return options.some((option) => option.value === chosen)
    ? options
    : [...options, { value: chosen, label: `${chosen} (no longer a role)` }];
}

function roleName(rules: SignInRules, key: string) {
  return (
    rules.roles.find((role) => role.key === key)?.name ??
    `${key} (no longer a role)`
  );
}

function Failure({ error }: { error: Error | null }) {
  return error === null ? null : (
    <p role="alert" className="text-sm font-medium text-err">
      {error.message}
    </p>
  );
}

export function AcceptedPeople({ rules }: { rules: SignInRules }) {
  const [domains, setDomains] = useState(rules.accepted_domains.join("\n"));
  const [defaultRole, setDefaultRole] = useState(rules.default_role);
  const entered = domains.split(/[\s,]+/).filter((domain) => domain !== "");
  const [asking, setAsking] = useState(false);
  const opening = entered.length === 0 && rules.accepted_domains.length > 0;
  const save = useMutation({
    mutationFn: () =>
      saveSignInRules({ accepted_domains: entered, default_role: defaultRole }),
    onSuccess: useSaved("Saved. This applies from the next single sign-on."),
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (opening) {
      setAsking(true);
    } else {
      save.mutate();
    }
  }

  return (
    <Panel
      title="Who may sign in with single sign-on"
      description="Applies as soon as you save. People who use a studio password are not affected."
    >
      <form
        aria-label="Who may sign in"
        onSubmit={submit}
        className="flex flex-col gap-4"
      >
        <div className="grid gap-x-8 gap-y-5 md:grid-cols-2">
          <Field
            label="Accepted email domains"
            hint="One per line: the part after the @ sign, such as reva.edu.in. Only an email address that Microsoft confirms and that ends in exactly one of these can sign in."
          >
            {(control) => (
              <TextArea
                {...control}
                rows={4}
                spellCheck={false}
                value={domains}
                onChange={(event) => {
                  setDomains(event.target.value);
                }}
              />
            )}
          </Field>
          <Field
            label="Role for people in no mapped group"
            hint="Given at sign-in to a person who is in no mapped group and has no role of their own. People who already have a role keep it."
          >
            {(control) => (
              <Select
                {...control}
                options={roleOptions(rules, defaultRole)}
                value={defaultRole}
                onChange={(event) => {
                  setDefaultRole(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        {entered.length === 0 ? (
          <p className="text-sm font-medium text-warn">
            No restriction: with an empty list, anyone in the Microsoft
            directory can sign in, whatever their email address.
          </p>
        ) : null}
        <div className="flex justify-end">
          <Button type="submit" busy={save.isPending}>
            Save rules
          </Button>
        </div>
        <Failure error={save.error} />
      </form>
      {asking ? (
        <ConfirmDialog
          title="Let anyone in the directory sign in?"
          detail="With no accepted domain, anyone in the Microsoft directory can sign in through single sign-on, whatever their email address."
          confirm="Remove the restriction"
          danger
          onConfirm={() => {
            setAsking(false);
            save.mutate();
          }}
          onClose={() => {
            setAsking(false);
          }}
        />
      ) : null}
    </Panel>
  );
}

export function GroupRoles({ rules }: { rules: SignInRules }) {
  const [group, setGroup] = useState("");
  const [role, setRole] = useState(rules.default_role);
  const [editing, setEditing] = useState<SignInGroupRole | null>(null);
  const mapped = useSaved("Group saved. Its role is given at the next sign-in.");
  const add = useMutation({
    mutationFn: () => mapSignInGroup(group.trim(), role),
    onSuccess: (saved) => {
      setGroup("");
      mapped(saved);
    },
  });
  const edit = useMutation({
    mutationFn: (change: SignInGroupRole) =>
      mapSignInGroup(change.group, change.role),
    onSuccess: (saved) => {
      setEditing(null);
      mapped(saved);
    },
  });
  const remove = useMutation({
    mutationFn: unmapSignInGroup,
    onSuccess: useSaved("Group removed."),
  });
  const last = rules.groups.length === 1;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    add.mutate();
  }

  const columns: Column<SignInGroupRole>[] = [
    {
      header: "Microsoft group ID",
      cell: (row) => <span className="font-mono text-xs">{row.group}</span>,
    },
    {
      header: "Role",
      cell: (row) =>
        editing?.group === row.group ? (
          <Select
            aria-label={`Role for group ${row.group}`}
            options={roleOptions(rules, editing.role)}
            value={editing.role}
            onChange={(event) => {
              setEditing({ group: row.group, role: event.target.value });
            }}
          />
        ) : (
          roleName(rules, row.role)
        ),
    },
    {
      header: "Change",
      cell: (row) =>
        editing?.group === row.group ? (
          <div className="flex flex-wrap gap-2">
            <Button
              variant="primary"
              size="sm"
              busy={edit.isPending}
              aria-label={`Save role for group ${row.group}`}
              onClick={() => {
                edit.mutate(editing);
              }}
            >
              Save
            </Button>
            <Button
              size="sm"
              onClick={() => {
                setEditing(null);
              }}
            >
              Cancel
            </Button>
          </div>
        ) : (
          <div className="flex flex-wrap gap-2">
            <Button
              size="sm"
              aria-label={`Edit group ${row.group}`}
              onClick={() => {
                edit.reset();
                setEditing(row);
              }}
            >
              Edit
            </Button>
            <ConfirmButton
              danger
              title="Remove this group?"
              detail={
                last && rules.file_groups.length === 0
                  ? "This is the last mapped group. Roles that groups have given so far stay with people until an administrator removes them on People."
                  : "People in this group lose the role it gave them the next time they sign in."
              }
              confirm="Remove group"
              disabled={remove.isPending}
              aria-label={`Remove group ${row.group}`}
              onConfirm={() => {
                remove.mutate(row.group);
              }}
            >
              Remove
            </ConfirmButton>
          </div>
        ),
    },
  ];

  return (
    <Panel
      title="Microsoft groups and roles"
      description="A person in a mapped group gets its role at sign-in and loses it when they leave the group. Roles given by hand on People are kept."
    >
      <div className="flex flex-col gap-4">
        {rules.groups.length > 0 ? (
          <Table
            caption="Microsoft groups and the roles they give"
            columns={columns}
            rows={rules.groups}
            rowKey={(row) => row.group}
          />
        ) : rules.file_groups.length > 0 ? (
          <div className="flex flex-col gap-2 text-sm text-text">
            <p>
              No group is mapped here, so the mapping in the server
              configuration file is used. Adding a group here replaces all of
              it.
            </p>
            <ul className="list-disc pl-5">
              {rules.file_groups.map((row) => (
                <li key={row.group}>
                  <span className="font-mono text-xs">{row.group}</span>
                  {` gives ${roleName(rules, row.role)}`}
                </li>
              ))}
            </ul>
          </div>
        ) : (
          <p className="text-sm text-muted">
            No group is mapped. Everyone who signs in gets the role for people
            in no mapped group, unless they have a role of their own.
          </p>
        )}
        <Failure error={edit.error ?? remove.error} />
        <form
          aria-label="Add a Microsoft group"
          onSubmit={submit}
          className="grid items-end gap-4 md:grid-cols-[2fr_1fr_auto]"
        >
          <Field label="Group Object ID">
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={200}
                autoComplete="off"
                spellCheck={false}
                placeholder="1b2c3d4e-0000-4a5b-8c6d-7e8f9a0b1c2d"
                value={group}
                onChange={(event) => {
                  setGroup(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Role it gives">
            {(control) => (
              <Select
                {...control}
                options={roleOptions(rules, role)}
                value={role}
                onChange={(event) => {
                  setRole(event.target.value);
                }}
              />
            )}
          </Field>
          <Button type="submit" busy={add.isPending}>
            Add group
          </Button>
        </form>
        <p className="text-xs text-muted">
          Copy the Object ID from the group&apos;s Overview page in Microsoft
          Entra. If a person is in more groups than the sign-in token can list,
          their sign-in is refused while any group is mapped.
        </p>
        <Failure error={add.error} />
      </div>
    </Panel>
  );
}
