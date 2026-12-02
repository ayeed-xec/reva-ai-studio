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
    <div className="flex flex-col gap-4">
      {limitedToOnePlace ? (
        <p className="text-xs text-muted">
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
          <fieldset key={group} className="flex flex-col gap-2 rounded-box border border-line p-3">
            <legend className="px-1 text-xs font-semibold text-ink">{group}</legend>
            {inGroup.map((entry) => {
              const unavailable = limitedToOnePlace && !entry.scopable;
              return (
                <label
                  key={entry.key}
                  className={`flex flex-wrap items-center gap-2 text-sm ${unavailable ? 'text-muted' : 'text-text'}`}
                >
                  <input
                    type="checkbox"
                    checked={chosen.has(entry.key)}
                    disabled={unavailable}
                    onChange={(event) => {
                      onToggle(entry.key, event.target.checked);
                    }}
                  />
                  {entry.label}
                  {entry.fullControl === true ? (
                    <Pill tone="warn">Full control: only give this to administrators</Pill>
                  ) : null}
                </label>
              );
            })}
          </fieldset>
        );
      })}
    </div>
  );
}
