import { useQuery } from "@tanstack/react-query";
import { useId } from "react";
import { Field, Select, TextInput } from "../../ui/Field";
import {
  batchChoicesQuery,
  type BatchChoice,
  type BatchRule,
  type FeaturePolicy,
  type PolicyValue,
} from "./api";

type Of<Kind extends FeaturePolicy["kind"]> = Extract<
  FeaturePolicy,
  { kind: Kind }
>;

interface FieldProps<Kind extends FeaturePolicy["kind"]> {
  policy: Of<Kind>;
  value: Of<Kind>["value"];
  onChange: (value: PolicyValue) => void;
}

function FlagField({ policy, value, onChange }: FieldProps<"flag">) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1 md:col-span-2">
      <label
        htmlFor={id}
        className="flex items-center gap-2 text-sm font-medium text-ink"
      >
        <input
          className="size-4 accent-action"
          id={id}
          type="checkbox"
          aria-describedby={`${id}-hint`}
          checked={value}
          onChange={(event) => {
            onChange(event.target.checked);
          }}
        />
        {policy.label}
      </label>
      <p id={`${id}-hint`} className="text-xs text-muted">
        {policy.help}
      </p>
    </div>
  );
}

function ChoiceField({ policy, value, onChange }: FieldProps<"choice">) {
  return (
    <Field label={policy.label} hint={policy.help}>
      {(control) => (
        <Select
          {...control}
          options={policy.options}
          value={value}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
    </Field>
  );
}

function labelWithUnit({ label, unit }: Of<"number">) {
  return label.toLowerCase().includes(unit.toLowerCase())
    ? label
    : `${label} (${unit})`;
}

function NumberField({ policy, value, onChange }: FieldProps<"number">) {
  const outside = value < policy.min || value > policy.max;
  return (
    <Field
      label={labelWithUnit(policy)}
      hint={policy.help}
      error={
        outside
          ? `Enter a whole number from ${String(policy.min)} to ${String(policy.max)}.`
          : undefined
      }
    >
      {(control) => (
        <TextInput
          {...control}
          type="number"
          inputMode="numeric"
          min={policy.min}
          max={policy.max}
          step={1}
          value={String(value)}
          onChange={(event) => {
            onChange(Math.trunc(Number(event.target.value)));
          }}
        />
      )}
    </Field>
  );
}

function BatchList({
  rule,
  choices,
  onChange,
}: {
  rule: BatchRule;
  choices: readonly BatchChoice[];
  onChange: (value: PolicyValue) => void;
}) {
  if (choices.length === 0) {
    return (
      <p className="text-sm text-muted">
        There are no batches yet. Add them on People first.
      </p>
    );
  }
  return (
    <ul className="flex flex-col gap-1 pl-6">
      {choices.map((batch) => (
        <li key={batch.id}>
          <label className="flex items-center gap-2 text-sm text-text">
            <input
              className="size-4 accent-action"
              type="checkbox"
              checked={rule.batches.includes(batch.id)}
              onChange={(event) => {
                const batches = event.target.checked
                  ? [...rule.batches, batch.id]
                  : rule.batches.filter((chosen) => chosen !== batch.id);
                onChange({ all: false, batches });
              }}
            />
            {batch.name}
          </label>
        </li>
      ))}
    </ul>
  );
}

function BatchesField({ policy, value, onChange }: FieldProps<"batches">) {
  const name = useId();
  const choices = useQuery(batchChoicesQuery);
  const noneChosen = !value.all && value.batches.length === 0;
  return (
    <fieldset className="flex flex-col gap-2 md:col-span-2">
      <legend className="text-sm font-medium text-ink">{policy.label}</legend>
      <p className="text-xs text-muted">{policy.help}</p>
      <label className="flex items-center gap-2 text-sm text-text">
        <input
          className="size-4 accent-action"
          type="radio"
          name={name}
          checked={value.all}
          onChange={() => {
            onChange({ all: true, batches: [] });
          }}
        />
        Every batch
      </label>
      <label className="flex items-center gap-2 text-sm text-text">
        <input
          className="size-4 accent-action"
          type="radio"
          name={name}
          checked={!value.all}
          onChange={() => {
            onChange({ all: false, batches: value.batches });
          }}
        />
        Only the batches I choose
      </label>
      {value.all ? null : choices.data === undefined ? (
        <p className="text-sm text-muted">
          {choices.isError
            ? "The batches could not be loaded."
            : "Loading the batches"}
        </p>
      ) : (
        <BatchList rule={value} choices={choices.data} onChange={onChange} />
      )}
      {noneChosen ? (
        <p className="text-xs font-medium text-err">
          Choose at least one batch, or allow every batch.
        </p>
      ) : null}
    </fieldset>
  );
}

export function PolicyField({
  policy,
  value,
  onChange,
}: {
  policy: FeaturePolicy;
  value: PolicyValue;
  onChange: (value: PolicyValue) => void;
}) {
  switch (policy.kind) {
    case "flag":
      return (
        <FlagField
          policy={policy}
          value={typeof value === "boolean" ? value : policy.value}
          onChange={onChange}
        />
      );
    case "choice":
      return (
        <ChoiceField
          policy={policy}
          value={typeof value === "string" ? value : policy.value}
          onChange={onChange}
        />
      );
    case "number":
      return (
        <NumberField
          policy={policy}
          value={typeof value === "number" ? value : policy.value}
          onChange={onChange}
        />
      );
    case "batches":
      return (
        <BatchesField
          policy={policy}
          value={typeof value === "object" ? value : policy.value}
          onChange={onChange}
        />
      );
  }
}

export function policyIsValid(policy: FeaturePolicy, value: PolicyValue) {
  if (policy.kind === "number") {
    return (
      typeof value === "number" &&
      Number.isInteger(value) &&
      value >= policy.min &&
      value <= policy.max
    );
  }
  if (policy.kind === "batches") {
    return typeof value === "object" && (value.all || value.batches.length > 0);
  }
  return true;
}

export function describeValue(
  policy: FeaturePolicy | undefined,
  value: PolicyValue,
  batches: readonly BatchChoice[],
): string {
  if (typeof value === "boolean") {
    return value ? "On" : "Off";
  }
  if (typeof value === "number") {
    return policy?.kind === "number"
      ? `${String(value)} ${policy.unit}`
      : String(value);
  }
  if (typeof value === "string") {
    return policy?.kind === "choice"
      ? (policy.options.find((option) => option.value === value)?.label ??
          value)
      : value;
  }
  if (value.all) {
    return "Every batch";
  }
  const names = value.batches.map(
    (id) => batches.find((batch) => batch.id === id)?.name ?? "a removed batch",
  );
  return names.length === 0 ? "No batches" : names.join(", ");
}
