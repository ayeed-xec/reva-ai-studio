import { Button } from "../../ui/Button";
import type { CheckState } from "./useConnectionChecks";

interface ConnectionActionsProps {
  note: string;
  edited: boolean;
  saving: boolean;
  canCheck: boolean;
  onCheck: () => void;
  check: CheckState;
  failure: Error | null;
}

export function ConnectionActions({
  note,
  edited,
  saving,
  canCheck,
  onCheck,
  check,
  failure,
}: ConnectionActionsProps) {
  const errors = [failure?.message, check.error].filter((error) => error !== undefined);
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3">
        <p className={`text-sm ${edited ? "text-warn" : "text-muted"}`}>
          {edited ? "Not saved yet." : note}
        </p>
        <div className="ml-auto flex flex-wrap justify-end gap-2">
          <Button disabled={check.busy || !canCheck || edited} onClick={onCheck}>
            {check.busy ? "Checking" : "Check connection"}
          </Button>
          <Button type="submit" variant="primary" disabled={saving}>
            {saving ? "Saving" : "Save"}
          </Button>
        </div>
      </div>
      {check.result === undefined ? null : (
        <p
          role="status"
          className={`text-sm font-medium ${check.result.connected ? "text-ok" : "text-err"}`}
        >
          {check.result.message}
        </p>
      )}
      {errors.map((error) => (
        <p key={error} role="alert" className="text-sm font-medium text-err">
          {error}
        </p>
      ))}
    </div>
  );
}
