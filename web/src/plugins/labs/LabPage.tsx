import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { topicOf } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { LabCover } from '../../ui/LabCover';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { assignedFilePath, assignedLabQuery } from './api';
import { aiHelpLabels, deviceLabels } from './experimentsApi';
import { ChangeSummary } from './ExperimentsPanel';
import { describeSlot, dueIn, formatMoment, statusLabels } from './labels';

function Fact({ name, children }: { name: string; children: string }) {
  return (
    <div className="flex flex-col gap-1">
      <dt className="text-sm text-muted">{name}</dt>
      <dd className="m-0 text-base font-medium text-ink">{children}</dd>
    </div>
  );
}

export default function LabPage() {
  const { assignmentId = '' } = useParams();
  const page = useQuery(assignedLabQuery(assignmentId));
  return (
    <QueryStatus query={page} loading="Loading the lab" failure="The lab could not be loaded">
      {({ lab, summary, manifest, files, experiments, changes }) => (
        <div className="flex flex-col gap-10">
          <div className="aspect-[16/5] overflow-hidden rounded-panel">
            <LabCover lab={lab.lab_id} title={lab.title} />
          </div>
          <div className="flex flex-wrap items-end justify-between gap-x-10 gap-y-6">
            <div className="flex max-w-2xl flex-col gap-2">
              {topicOf(lab.slug) === undefined ? null : <p className="text-sm text-muted">{topicOf(lab.slug)?.topic}</p>}
              <h1 className="text-2xl font-medium tracking-[-0.035em] text-ink">{lab.title}</h1>
              {summary === '' ? null : <p className="text-md text-muted">{summary}</p>}
            </div>
            <div className="flex flex-wrap items-center gap-3">
              <ButtonLink to={`/grading/assignments/${lab.assignment_id}`}>
                {lab.status === 'not_started' ? 'Submit a file' : 'See my submission'}
              </ButtonLink>
              <ButtonLink variant="primary" to={`/notebooks/${lab.lab_id}`}>
                Open notebook
              </ButtonLink>
            </div>
          </div>
          <dl className="grid gap-5 rounded-lg bg-bg p-6 shadow-cell sm:grid-cols-2 lg:grid-cols-4">
            <Fact name="Your work">{statusLabels[lab.status].label}</Fact>
            <Fact name="Compute">{(topicOf(lab.slug)?.gpu ?? manifest.rung === 'training_slice') ? 'GPU' : 'CPU'}</Fact>
            <Fact name="Due">{`${formatMoment(lab.due_at)}${lab.status === 'not_started' && dueIn(lab.due_at, new Date()).label === 'Past due' ? ' (past due)' : ''}`}</Fact>
            <Fact name="Class">{lab.class_slot === null ? 'Work at your own pace' : describeSlot(lab.class_slot)}</Fact>
          </dl>
          {changes === null ? null : (
            <Panel title="This lab was corrected">
              <ChangeSummary notice={changes} />
              <p className="mt-2 text-sm text-muted">Your work is kept.</p>
            </Panel>
          )}
          {experiments.length === 0 ? null : (
            <Panel title="Experiments">
              <ol className="flex flex-col gap-3">
                {experiments.map((experiment) => (
                  <li key={experiment.position} className="flex flex-col gap-1 text-sm">
                    <span className="font-semibold text-ink">{`${String(experiment.position + 1)}. ${experiment.title}`}</span>
                    <span className="text-muted">
                      {`${deviceLabels[experiment.device]}, ${String(experiment.minutes)} minutes, ${String(experiment.marks)} marks, AI help: ${aiHelpLabels[experiment.ai_help]}`}
                    </span>
                    {experiment.aim === '' ? null : <span>{experiment.aim}</span>}
                    {experiment.instructions === '' ? null : <span className="whitespace-pre-wrap">{experiment.instructions}</span>}
                    {experiment.required_names.length === 0 ? null : (
                      <span>{`Define: ${experiment.required_names.join(', ')}`}</span>
                    )}
                  </li>
                ))}
              </ol>
            </Panel>
          )}
          <Panel title="Lab files" flush>
            {files.length === 0 ? (
              <div className="p-4">
                <EmptyState title="This lab has no files" detail="Ask your faculty member to check the lab files." />
              </div>
            ) : (
              <ul aria-label="Lab files">
                {files.map((name) => (
                  <li key={name} className="flex items-center justify-between gap-3 px-5 py-3">
                    <span className="font-mono text-sm">{name}</span>
                    <a href={assignedFilePath(lab.assignment_id, name)} download={name} className="text-sm font-medium text-action">
                      Download {name}
                    </a>
                  </li>
                ))}
              </ul>
            )}
          </Panel>
        </div>
      )}
    </QueryStatus>
  );
}
