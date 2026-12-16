import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { Dialog, DialogActions } from "../../ui/Dialog";
import { Field, TextArea } from "../../ui/Field";
import {
  PlanFields,
  PlanRowsTable,
  draftOf,
  overridesOf,
  type PlanDraft,
} from "./PlanFields";
import {
  describeAlternative,
  describeDecision,
  labPlanQuery,
  previewLabPlan,
  saveLabPlan,
  type LabPlan,
} from "./api";

function PlanSummary({ plan }: { plan: LabPlan }) {
  const { decision } = plan;
  return (
    <div className="flex flex-col gap-2 text-sm">
      <dl className="grid grid-cols-2 gap-1 sm:grid-cols-4">
        <dt className="text-muted">Groups</dt>
        <dd>{plan.groups}</dd>
        <dt className="text-muted">Turn</dt>
        <dd>{plan.turnMinutes} min</dd>
        <dt className="text-muted">Working</dt>
        <dd>{plan.workingMinutes} min</dd>
        <dt className="text-muted">GPU seats</dt>
        <dd>{plan.seats}</dd>
        <dt className="text-muted">Students a share</dt>
        <dd>{plan.studentsPerShare}</dd>
        <dt className="text-muted">GPU minutes a student needs</dt>
        <dd>{plan.gpuMinutesPerStudent}</dd>
      </dl>
      <p className="font-semibold">{describeDecision(decision)}</p>
      {decision.outcome === "alternatives" ? (
        <ul aria-label="Alternatives" className="list-disc pl-5">
          {(decision.options ?? []).map((option, index) => (
            <li key={index}>{describeAlternative(option)}</li>
          ))}
        </ul>
      ) : null}
      {plan.memoryWarning === null ? null : (
        <p role="note" aria-label="Memory warning" className="text-warn">
          {plan.memoryWarning}
        </p>
      )}
      {plan.warnings.length === 0 ? null : (
        <ul aria-label="Warnings" className="list-disc pl-5 text-warn">
          {plan.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
      <PlanRowsTable rows={plan.rows} caption="Groups and GPU turns" />
    </div>
  );
}

function Editor({
  id,
  current,
  onClose,
}: {
  id: string;
  current: LabPlan;
  onClose: () => void;
}) {
  const client = useQueryClient();
  const [draft, setDraft] = useState<PlanDraft>(() =>
    draftOf(current.overrides),
  );
  const [proposed, setProposed] = useState<LabPlan>(current);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    let live = true;
    const timer = setTimeout(() => {
      previewLabPlan(id, overridesOf(draft)).then(
        (plan) => {
          if (live) {
            setProposed(plan);
            setError(null);
          }
        },
        (failure: unknown) => {
          if (live) {
            setError(
              failure instanceof Error
                ? failure.message
                : "The preview failed.",
            );
          }
        },
      );
    }, 300);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [id, draft]);

  async function onSave() {
    setBusy(true);
    setError(null);
    try {
      await saveLabPlan(id, overridesOf(draft));
      await client.invalidateQueries({ queryKey: ["planner"] });
      onClose();
    } catch (failure) {
      setError(
        failure instanceof Error
          ? failure.message
          : "The plan could not be saved.",
      );
    } finally {
      setBusy(false);
    }
  }

  const needsReason = proposed.needsReason;
  const missingReason = needsReason && draft.reason.trim() === "";
  return (
    <>
      {current.started ? (
        <p role="alert" className="text-sm text-err">
          This lab has started. Change turns from the live class page.
        </p>
      ) : null}
      <PlanFields
        draft={draft}
        onChange={setDraft}
        automatic={current.automatic}
        disabled={current.started}
      />
      {needsReason ? (
        <Field
          label="Why put more students on a share than memory allows?"
          hint="Kept in the audit log."
        >
          {(control) => (
            <TextArea
              {...control}
              value={draft.reason}
              onChange={(event) => {
                setDraft({ ...draft, reason: event.target.value });
              }}
            />
          )}
        </Field>
      ) : null}
      {error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {error}
        </p>
      )}
      <PlanSummary plan={proposed} />
      <DialogActions>
        <Button
          variant="ghost"
          onClick={() => {
            setDraft(draftOf({}));
          }}
        >
          Use automatic plan
        </Button>
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="primary"
          busy={busy}
          disabled={current.started || missingReason || error !== null}
          onClick={() => void onSave()}
        >
          Save plan
        </Button>
      </DialogActions>
    </>
  );
}

export function LabPlanDialog({
  id,
  title,
  onClose,
}: {
  id: string;
  title: string;
  onClose: () => void;
}) {
  const plan = useQuery(labPlanQuery(id));
  return (
    <Dialog
      wide
      title={`Plan ${title}`}
      description="This changes this session only; other weeks of a timetable keep their own plan. Choose how many students share a GPU, how many groups rotate and how long each turn lasts. Empty fields keep the automatic value. Students whose turn moves are told."
      onClose={onClose}
    >
      <QueryStatus
        query={plan}
        loading="Loading the plan"
        failure="The plan could not be loaded"
      >
        {(current) => <Editor id={id} current={current} onClose={onClose} />}
      </QueryStatus>
    </Dialog>
  );
}
