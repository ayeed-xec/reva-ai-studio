import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState, type FormEvent } from "react";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions } from "../../ui/Dialog";
import {
  batchChoicesQuery,
  featureRunningWork,
  featuresQuery,
  formatMoment,
  saveFeature,
  type FeatureCard,
  type FeatureChange,
  type FeatureSaved,
  type PolicyValue,
} from "./api";
import { describeValue, PolicyField, policyIsValid } from "./PolicyFields";
import { useUnsaved } from "../../shell/unsaved";

type Values = Record<string, PolicyValue>;

const alwaysOnReasons: Partial<Record<string, string>> = {
  access: "Without it nobody could sign in.",
  admin: "It includes this page.",
  people: "Every other feature needs it.",
  releases: "It tells everyone which version they are using.",
};

function alwaysOnReason(id: string) {
  return alwaysOnReasons[id] ?? "The studio needs this to work.";
}

function valuesOf(card: FeatureCard): Values {
  return Object.fromEntries(
    card.policies.map((policy) => [policy.key, policy.value]),
  );
}

function same(left: PolicyValue | undefined, right: PolicyValue | undefined) {
  return JSON.stringify(left) === JSON.stringify(right);
}

function Switch({
  title,
  on,
  onChange,
}: {
  title: string;
  on: boolean;
  onChange: (on: boolean) => void;
}) {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={on}
      aria-label={title}
      onClick={() => {
        onChange(!on);
      }}
      className={`flex h-8 items-center gap-2 text-sm font-medium ${on ? "text-ink" : "text-muted"}`}
    >
      <span
        aria-hidden="true"
        className={`flex h-6 w-10 shrink-0 items-center rounded-pill p-0.5 ${on ? "justify-end bg-ok" : "justify-start bg-muted"}`}
      >
        <span className="size-5 rounded-pill bg-bg" />
      </span>
      <span className="w-6 text-left">{on ? "On" : "Off"}</span>
    </button>
  );
}

function ConfirmOff({
  title,
  work,
  saving,
  onConfirm,
  onCancel,
}: {
  title: string;
  work: readonly string[];
  saving: boolean;
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <Dialog title={`Turn off ${title}?`} onClose={onCancel}>
      <div className="flex flex-col gap-3 text-sm text-text">
        <p>It is still in use:</p>
        <ul className="list-disc pl-5">
          {work.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
        <p className="text-muted">
          Its menu entry and pages close for everyone straight away. Nothing is
          deleted, and you can turn it back on here at any time.
        </p>
      </div>
      <DialogActions>
        <Button onClick={onCancel}>Keep it on</Button>
        <Button variant="primary" disabled={saving} onClick={onConfirm}>
          {saving ? "Turning off" : "Turn it off"}
        </Button>
      </DialogActions>
    </Dialog>
  );
}

function ChangeLine({
  change,
  card,
}: {
  change: FeatureChange;
  card: FeatureCard;
}) {
  const batches = useQuery({
    ...batchChoicesQuery,
    enabled: typeof change.after === "object",
  });
  if (change.field === "on") {
    return <li>{change.after === true ? "Turned on" : "Turned off"}</li>;
  }
  const policy = card.policies.find((field) => field.key === change.field);
  const known = batches.data ?? [];
  return (
    <li>
      {`${change.label}: was ${describeValue(policy, change.before, known)}, now ${describeValue(policy, change.after, known)}`}
    </li>
  );
}

function SavedSummary({ saved }: { saved: FeatureSaved }) {
  if (saved.changes.length === 0) {
    return (
      <p role="status" className="text-sm text-muted">
        Saved. Nothing had changed.
      </p>
    );
  }
  return (
    <div role="status" className="flex flex-col gap-1 text-sm text-text">
      <p className="font-medium text-ok">Saved. What changed:</p>
      <ul className="list-disc pl-5">
        {saved.changes.map((change) => (
          <ChangeLine key={change.field} change={change} card={saved.feature} />
        ))}
      </ul>
    </div>
  );
}

export function FeaturePanel({ card }: { card: FeatureCard }) {
  const queryClient = useQueryClient();
  const settingsId = useId();
  const [open, setOpen] = useState(false);
  const [on, setOn] = useState(card.on);
  const [values, setValues] = useState<Values>(() => valuesOf(card));
  const [baseline, setBaseline] = useState(card);
  const [work, setWork] = useState<readonly string[] | null>(null);

  const save = useMutation({
    mutationFn: () => saveFeature(card.id, { on, policy: values }),
    onSuccess: (saved) => {
      setWork(null);
      setBaseline(saved.feature);
      setOn(saved.feature.on);
      setValues(valuesOf(saved.feature));
      queryClient.setQueryData(featuresQuery.queryKey, (cards) =>
        cards?.map((each) => (each.id === card.id ? saved.feature : each)),
      );
    },
  });
  const check = useMutation({
    mutationFn: () => featureRunningWork(card.id),
    onSuccess: (running) => {
      if (running.length === 0) {
        save.mutate();
      } else {
        setWork(running);
      }
    },
    onError: (error) => {
      setWork([
        `The studio could not check what is still running: ${error.message}`,
      ]);
    },
  });

  const edited =
    on !== baseline.on ||
    baseline.policies.some((policy) => !same(values[policy.key], policy.value));
  useUnsaved(edited);
  const valid = card.policies.every((policy) =>
    policyIsValid(policy, values[policy.key] ?? policy.value),
  );
  const busy = save.isPending || check.isPending;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.reset();
    if (baseline.on && !on) {
      check.mutate();
    } else {
      save.mutate();
    }
  }

  const turningOff = baseline.on && !on;
  const adjustable = card.policies.length > 0;

  function undo() {
    save.reset();
    setOn(baseline.on);
    setValues(valuesOf(baseline));
  }

  return (
    <li className="px-6">
      <form aria-label={`${card.title} feature`} onSubmit={submit}>
        <div className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-6 gap-y-3 py-4 sm:grid-cols-[minmax(0,1fr)_5.5rem_4.5rem]">
          <div className="flex min-w-0 flex-col gap-0.5">
            <h3 className="text-base font-medium text-ink">{card.title}</h3>
            <p className="text-sm text-muted">
              {card.summary}
              {card.always_on ? ` ${alwaysOnReason(card.id)}` : null}
            </p>
            {baseline.saved === null ? null : (
              <p className="text-xs text-muted">
                {`Last changed ${formatMoment(baseline.saved.saved_at)} by ${baseline.saved.saved_by}.`}
              </p>
            )}
          </div>
          {adjustable ? (
            <div className="order-last col-span-2 sm:order-none sm:col-span-1 sm:justify-self-end">
              <Button
                size="sm"
                aria-expanded={open}
                aria-controls={settingsId}
                aria-label={`${open ? "Close" : "Open"} ${card.title} settings`}
                onClick={() => {
                  setOpen(!open);
                }}
              >
                {open ? "Close" : "Settings"}
              </Button>
            </div>
          ) : (
            <span className="max-sm:hidden" />
          )}
          {card.always_on ? null : (
            <Switch title={card.title} on={on} onChange={setOn} />
          )}
        </div>
        {adjustable ? (
          <div
            id={settingsId}
            hidden={!open}
            className="grid gap-x-8 gap-y-6 pt-2 pb-6 md:grid-cols-2"
          >
            {card.policies.map((policy) => (
              <PolicyField
                key={policy.key}
                policy={policy}
                value={values[policy.key] ?? policy.value}
                onChange={(value) => {
                  setValues((current) => ({ ...current, [policy.key]: value }));
                }}
              />
            ))}
          </div>
        ) : null}
        {edited || (open && adjustable) ? (
          <div className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 pb-5">
            <p className={`text-sm ${turningOff ? "text-warn" : "text-muted"}`}>
              {!edited
                ? "No changes to save."
                : !valid
                  ? "One of the settings needs a different value."
                  : turningOff
                    ? "Everyone loses its menu entry and pages when you save."
                    : "Not saved yet."}
            </p>
            <div className="ml-auto flex gap-2">
              {edited ? (
                <Button disabled={busy} onClick={undo}>
                  Undo
                </Button>
              ) : null}
              <Button
                type="submit"
                variant="primary"
                disabled={busy || !edited || !valid}
              >
                {busy ? "Saving" : "Save"}
              </Button>
            </div>
          </div>
        ) : null}
        {save.data === undefined || edited ? null : (
          <div className="pb-5">
            <SavedSummary saved={save.data} />
          </div>
        )}
        {save.error === null ? null : (
          <p role="alert" className="pb-5 text-sm font-medium text-err">
            {save.error.message}
          </p>
        )}
      </form>
      {work === null ? null : (
        <ConfirmOff
          title={card.title}
          work={work}
          saving={save.isPending}
          onConfirm={() => {
            save.mutate();
          }}
          onCancel={() => {
            setWork(null);
          }}
        />
      )}
    </li>
  );
}
