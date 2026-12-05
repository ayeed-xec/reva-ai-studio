import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useId, useRef, useState, type FormEvent } from "react";
import { Button } from "../../ui/Button";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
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

type Values = Record<string, PolicyValue>;

const alwaysOnReasons: Partial<Record<string, string>> = {
  access: "Sign-in and roles live here, so without it nobody could sign in. It cannot be turned off.",
  admin: "This is where administrators change settings, including this page, so it cannot be turned off.",
  people: "Accounts, batches and requests for GPU time live here, and every other feature needs them. It cannot be turned off.",
  releases: "What's new tells everyone which version they are using and what changed. It cannot be turned off.",
};

function alwaysOnReason(id: string) {
  return alwaysOnReasons[id] ?? "The studio needs this to work, so it cannot be turned off.";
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
      aria-label={`${title} is on`}
      onClick={() => {
        onChange(!on);
      }}
      className={`flex items-center gap-2 rounded-box border px-2.5 py-1 text-sm font-medium ${on ? "border-ok text-ok" : "border-line-strong text-muted"}`}
    >
      <span
        aria-hidden="true"
        className={`inline-block h-3 w-3 rounded-full ${on ? "bg-ok" : "bg-line-strong"}`}
      />
      {on ? "On" : "Off"}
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
  const titleId = useId();
  const box = useRef<HTMLDivElement>(null);

  useEffect(() => {
    box.current?.querySelector<HTMLElement>("button")?.focus();
  }, []);

  useEffect(() => {
    const close = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        onCancel();
      }
    };
    document.addEventListener("keydown", close);
    return () => {
      document.removeEventListener("keydown", close);
    };
  }, [onCancel]);

  return (
    <div className="fixed inset-0 z-50 flex items-center justify-center bg-ink/40 p-4">
      <div
        ref={box}
        role="dialog"
        aria-modal="true"
        aria-labelledby={titleId}
        className="flex w-full max-w-md flex-col gap-3 rounded-box border border-line bg-bg p-4 shadow-lg"
      >
        <h2 id={titleId} className="text-base font-semibold text-ink">
          {`Turn off ${title}?`}
        </h2>
        <p className="text-sm text-text">It is still in use:</p>
        <ul className="list-disc pl-5 text-sm text-text">
          {work.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
        <p className="text-sm text-muted">
          Its menu entry and pages close for everyone straight away. Nothing is
          deleted, and you can turn it back on here at any time.
        </p>
        <div className="flex flex-wrap justify-end gap-2">
          <Button onClick={onCancel}>Keep it on</Button>
          <Button variant="primary" disabled={saving} onClick={onConfirm}>
            {saving ? "Turning off" : "Turn it off"}
          </Button>
        </div>
      </div>
    </div>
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

  return (
    <Panel
      title={card.title}
      actions={
        card.always_on ? (
          <Pill tone="info">Always on</Pill>
        ) : (
          <Switch title={card.title} on={on} onChange={setOn} />
        )
      }
    >
      <form
        aria-label={`${card.title} feature`}
        onSubmit={submit}
        className="flex flex-col gap-3"
      >
        <p className="text-sm text-text">{card.summary}</p>
        {card.always_on ? (
          <p className="text-xs text-muted">{alwaysOnReason(card.id)}</p>
        ) : null}
        {!card.always_on && !on ? (
          <p className="text-sm text-warn">
            Off: nobody sees it in the menu and its pages say it is turned off.
          </p>
        ) : null}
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
        {baseline.saved === null ? null : (
          <p className="text-xs text-muted">
            {`Last changed ${formatMoment(baseline.saved.saved_at)} by ${baseline.saved.saved_by}.`}
          </p>
        )}
        {card.always_on && card.policies.length === 0 ? null : (
          <div className="flex flex-wrap gap-2">
            <Button
              type="submit"
              variant="primary"
              disabled={busy || !edited || !valid}
            >
              {busy ? "Saving" : "Save"}
            </Button>
          </div>
        )}
        {save.data === undefined ? null : <SavedSummary saved={save.data} />}
        {save.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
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
    </Panel>
  );
}
