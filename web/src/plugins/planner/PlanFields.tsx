import { Field, Select, TextInput } from "../../ui/Field";
import { Table } from "../../ui/Table";
import { clockRange } from "./moments";
import type { PlanOverrides, PlanRow } from "./api";

export interface PlanDraft {
  studentsPerShare: string;
  groups: string;
  turnMinutes: string;
  changeoverMinutes: string;
  seatCap: string;
  reason: string;
}

export const automaticDraft: PlanDraft = {
  studentsPerShare: "",
  groups: "",
  turnMinutes: "",
  changeoverMinutes: "",
  seatCap: "",
  reason: "",
};

function numberOrNull(text: string): number | null {
  const trimmed = text.trim();
  if (trimmed === "") {
    return null;
  }
  const value = Number(trimmed);
  return Number.isFinite(value) ? value : null;
}

function textOf(value: number | null | undefined): string {
  return value === null || value === undefined ? "" : String(value);
}

export function draftOf(overrides: PlanOverrides): PlanDraft {
  return {
    studentsPerShare: textOf(overrides.studentsPerShare),
    groups: textOf(overrides.groups),
    turnMinutes: textOf(overrides.turnMinutes),
    changeoverMinutes: textOf(overrides.changeoverMinutes),
    seatCap: textOf(overrides.seatCap),
    reason: overrides.reason ?? "",
  };
}

export function overridesOf(draft: PlanDraft): PlanOverrides {
  const perShare = numberOrNull(draft.studentsPerShare);
  return {
    studentsPerShare:
      perShare === 1 || perShare === 2 || perShare === 4 ? perShare : null,
    groups: numberOrNull(draft.groups),
    turnMinutes: numberOrNull(draft.turnMinutes),
    changeoverMinutes: numberOrNull(draft.changeoverMinutes),
    seatCap: numberOrNull(draft.seatCap),
    reason: draft.reason,
  };
}

export interface Automatic {
  studentsPerShare: number;
  groups: number;
  turnMinutes: number;
  changeoverMinutes: number;
  seats: number;
}

function autoHint(value: number | undefined, unit = ""): string {
  return value === undefined
    ? "Leave empty for the automatic value."
    : `Empty means automatic: ${String(value)}${unit}.`;
}

export function PlanFields({
  draft,
  onChange,
  automatic,
  disabled = false,
}: {
  draft: PlanDraft;
  onChange: (draft: PlanDraft) => void;
  automatic?: Automatic | undefined;
  disabled?: boolean;
}) {
  const set = (key: keyof PlanDraft) => (value: string) => {
    onChange({ ...draft, [key]: value });
  };
  const number = (label: string, key: keyof PlanDraft, hint: string) => (
    <Field label={label} hint={hint}>
      {(control) => (
        <TextInput
          {...control}
          type="number"
          min={1}
          disabled={disabled}
          value={draft[key]}
          placeholder="Automatic"
          onChange={(event) => {
            set(key)(event.target.value);
          }}
        />
      )}
    </Field>
  );
  return (
    <div className="grid gap-x-6 gap-y-5 sm:grid-cols-2">
      <Field
        label="Students per GPU share"
        hint={autoHint(automatic?.studentsPerShare)}
      >
        {(control) => (
          <Select
            {...control}
            disabled={disabled}
            value={draft.studentsPerShare}
            options={[
              { value: "", label: "Automatic (from measured memory)" },
              { value: "4", label: "4 students a share" },
              { value: "2", label: "2 students a share" },
              { value: "1", label: "1 student a share" },
            ]}
            onChange={(event) => {
              set("studentsPerShare")(event.target.value);
            }}
          />
        )}
      </Field>
      {number(
        "Groups",
        "groups",
        `${autoHint(automatic?.groups)} Turn length follows.`,
      )}
      {number(
        "Turn length (min)",
        "turnMinutes",
        `${autoHint(automatic?.turnMinutes, " min")} Groups follow.`,
      )}
      {number(
        "Changeover (min)",
        "changeoverMinutes",
        autoHint(automatic?.changeoverMinutes, " min"),
      )}
      {number("GPU seat cap", "seatCap", autoHint(automatic?.seats, " seats"))}
    </div>
  );
}

export function PlanRowsTable({
  rows,
  caption,
}: {
  rows: readonly PlanRow[];
  caption: string;
}) {
  return (
    <Table
      caption={caption}
      rows={rows}
      rowKey={(row) => String(row.group)}
      columns={[
        { header: "Group", cell: (row) => <span className="whitespace-nowrap">{`Group ${String(row.group)}`}</span> },
        {
          header: "Time",
          cell: (row) => <span className="whitespace-nowrap">{clockRange(row.startsAt, row.endsAt)}</span>,
        },
        {
          header: "Working min",
          numeric: true,
          cell: (row) => String(row.workingMinutes),
        },
        { header: "Students", numeric: true, cell: (row) => String(row.students) },
      ]}
    />
  );
}
