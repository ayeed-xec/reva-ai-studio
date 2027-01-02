import { Pill } from '../../ui/Pill';
import type { AccessCataloguePermission } from './api';
import { describePermission, permissionGroups } from './permissionLabels';

interface PermissionPickerProps {
  catalogue: readonly AccessCataloguePermission[];
  chosen: ReadonlySet<string>;
  limitedToOnePlace: boolean;
  onToggle: (key: string, on: boolean) => void;
}

export function PermissionPicker({ catalogue, chosen, limitedToOnePlace, onToggle }: PermissionPickerProps) {
  const entries = catalogue.map((permission) => ({ ...permission, ...describePermission(permission.key) }));
  return (
    <div className="flex flex-col gap-8">
      {limitedToOnePlace ? (
        <p className="text-sm text-muted">
          A role for one batch or one lab can only hold the choices that apply to a single batch or lab. The others are
          greyed out.
        </p>
      ) : null}
      {permissionGroups.map((group) => {
        const inGroup = entries.filter((entry) => entry.group === group);
        if (inGroup.length === 0) {
          return null;
        }
        return (
          <fieldset key={group} className="m-0 grid min-w-0 gap-x-10 gap-y-3 md:grid-cols-2">
            <legend className="mb-3 text-base font-medium text-ink">{group}</legend>
            {inGroup.map((entry) => {
              const unavailable = limitedToOnePlace && !entry.scopable;
              return (
                <label
                  key={entry.key}
                  className={`flex items-start gap-3 text-sm ${unavailable ? 'text-muted' : 'text-text'}`}
                >
                  <input
                    type="checkbox"
                    className="mt-0.5 size-4 shrink-0 accent-action"
                    checked={chosen.has(entry.key)}
                    disabled={unavailable}
                    onChange={(event) => {
                      onToggle(entry.key, event.target.checked);
                    }}
                  />
                  <span className="flex min-w-0 flex-col items-start gap-1.5">
                    {entry.label}
                    {entry.fullControl === true ? (
                      <Pill tone="warn">Full control: only give this to administrators</Pill>
                    ) : null}
                  </span>
                </label>
              );
            })}
          </fieldset>
        );
      })}
    </div>
  );
}
