import { useId } from 'react';
import { Button } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { Pill } from '../../ui/Pill';
import type { AccessRole } from './api';
import { describePermission, permissionGroups } from './permissionLabels';
import { appliesTo } from './places';

interface RoleRowProps {
  role: AccessRole;
  people: number | undefined;
  editable: boolean;
  open: boolean;
  onToggle: () => void;
  onEdit: () => void;
}

function peopleCount(people: number | undefined, given: number) {
  if (people === undefined) {
    return given === 1 ? 'Given once' : `Given ${String(given)} times`;
  }
  return people === 1 ? '1 person' : `${String(people)} people`;
}

function RoleDetail({ role, editable, onEdit }: Pick<RoleRowProps, 'role' | 'editable' | 'onEdit'>) {
  const permissions = role.permissions.map((key) => ({ key, ...describePermission(key) }));
  const groups = permissionGroups
    .map((group) => ({ group, entries: permissions.filter((entry) => entry.group === group) }))
    .filter(({ entries }) => entries.length > 0);
  return (
    <div className="flex flex-col gap-6 px-6 pt-5 pb-6">
      {groups.length === 0 ? (
        <p className="text-sm text-muted">This role cannot do anything yet.</p>
      ) : (
        <div className="gap-10 md:columns-2">
          {groups.map(({ group, entries }) => (
            <div key={group} className="mb-5 break-inside-avoid">
              <h3 className="mb-2 text-sm font-medium text-ink">{group}</h3>
              <ul className="flex flex-col gap-1.5 text-sm text-text">
                {entries.map((entry) => (
                  <li key={entry.key}>
                    {entry.label} {entry.fullControl === true ? <Pill tone="warn">Full control</Pill> : null}
                  </li>
                ))}
              </ul>
            </div>
          ))}
        </div>
      )}
      {role.builtin ? (
        <p className="text-sm text-muted">Built-in roles are locked and cannot be changed.</p>
      ) : editable ? (
        <div className="flex justify-end">
          <Button aria-label={`Edit ${role.name}`} onClick={onEdit}>
            Edit role
          </Button>
        </div>
      ) : (
        <p className="text-sm text-muted">Choose Allow changes to edit this role.</p>
      )}
    </div>
  );
}

export function RoleRow({ role, people, editable, open, onToggle, onEdit }: RoleRowProps) {
  const detailId = useId();
  return (
    <li>
      <button
        type="button"
        aria-expanded={open}
        aria-controls={open ? detailId : undefined}
        onClick={onToggle}
        className="flex w-full cursor-pointer items-center gap-6 px-6 py-4 text-left hover:bg-side"
      >
        <span className="mr-auto flex min-w-0 flex-col gap-0.5">
          <span className="text-base font-medium text-ink">{role.name}</span>
          {role.description === '' ? null : <span className="text-sm text-muted">{role.description}</span>}
          <span className="text-sm text-muted sm:hidden">
            {appliesTo(role.scope)}, {peopleCount(people, role.holders)}
          </span>
        </span>
        <span className="hidden w-24 shrink-0 text-sm text-muted sm:block">{appliesTo(role.scope)}</span>
        <span className="hidden w-28 shrink-0 text-right text-sm text-text tabular-nums sm:block">
          {peopleCount(people, role.holders)}
        </span>
        <span className={`shrink-0 text-muted ${open ? 'rotate-180' : ''}`}>
          <Icon name="down" size={14} />
        </span>
      </button>
      {open ? (
        <div id={detailId}>
          <RoleDetail role={role} editable={editable} onEdit={onEdit} />
        </div>
      ) : null}
    </li>
  );
}
