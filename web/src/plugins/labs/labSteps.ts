import type { LabDetail } from './api';
import { teamSummary } from './labels';
import type { LabStep, StepState } from './Steps';
import type { LabTrialState } from './trialApi';

export const requiredFiles = ['notebook.ipynb', 'checks.py'];

const trialDetails: Record<LabTrialState, string> = {
  running: 'Checking now',
  checked: 'Checked',
  timed_out: 'Ran out of time, try again',
  stopped: 'Did not finish, try again',
};

const order: readonly LabStep[] = ['content', 'test', 'publish', 'team'];

export function stepParam(value: string | null) {
  return order.find((step) => step === value) ?? null;
}

function contentStep(lab: LabDetail): StepState {
  const files = lab.versions[0]?.files ?? [];
  const missing = requiredFiles.filter((name) => !files.includes(name));
  return {
    id: 'content',
    label: 'Content',
    detail:
      missing.length === 0
        ? `${String(files.length)} ${files.length === 1 ? 'file' : 'files'}`
        : `Add ${missing.join(' and ')}`,
    done: missing.length === 0,
  };
}

function testStep(lab: LabDetail): StepState {
  const version = lab.versions[0];
  const trial = lab.trials
    .filter((entry) => entry.version === version?.number)
    .sort((one, other) => Date.parse(other.at) - Date.parse(one.at))[0];
  const published = version !== undefined && version.published_at !== null;
  return {
    id: 'test',
    label: 'Test',
    detail: trial === undefined ? (published ? 'No trial of this version' : 'Try the lab') : trialDetails[trial.state],
    done: trial?.state === 'checked',
  };
}

function publishStep(lab: LabDetail): StepState {
  const batches = new Set(lab.assignments.map((assignment) => assignment.cohort_id)).size;
  return {
    id: 'publish',
    label: 'Publish',
    detail: batches === 0 ? 'Publish to a batch' : `${String(batches)} ${batches === 1 ? 'batch' : 'batches'}`,
    done: batches > 0,
  };
}

function teamStep(lab: LabDetail): StepState {
  const lead = teamSummary(lab.team);
  return { id: 'team', label: 'Team', detail: lead ?? 'Add a lead', done: lead !== null };
}

export function stepsOf(lab: LabDetail): StepState[] {
  return [contentStep(lab), testStep(lab), publishStep(lab), teamStep(lab)];
}

export function nextStep(lab: LabDetail, { canEdit, canManage }: { canEdit: boolean; canManage: boolean }): LabStep | null {
  const draft = lab.versions[0]?.published_at === null;
  if (lab.team.length === 0 && canManage) {
    return 'team';
  }
  if (canEdit && !contentStep(lab).done) {
    return 'content';
  }
  if (canEdit && draft && !testStep(lab).done) {
    return 'test';
  }
  return lab.assignments.length === 0 || (canEdit && draft) ? 'publish' : null;
}
