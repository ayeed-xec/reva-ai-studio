import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { assignedFilePath, assignedLabQuery, type Manifest } from './api';
import { aiHelpLabels, deviceLabels } from './experimentsApi';
import { ChangeSummary } from './ExperimentsPanel';
import { describeSlot, formatMoment, rungLabels, runtimeLabels } from './labels';

function usesClassModel(manifest: Manifest) {
  return manifest.rung === 'class_model' ? 'Yes' : 'No';
}

export default function LabPage() {
  const { assignmentId = '' } = useParams();
  const page = useQuery(assignedLabQuery(assignmentId));
  return (
    <QueryStatus query={page} loading="Loading the lab" failure="The lab could not be loaded">
      {({ lab, summary, manifest, files, experiments, changes }) => (
        <div className="flex flex-col gap-4">
          <PageHead
            title={`${lab.slug} · ${lab.title}`}
            {...(summary === '' ? {} : { subtitle: summary })}
            actions={
              <>
                <ButtonLink to="/labs">All labs</ButtonLink>
                <ButtonLink to={`/grading/assignments/${lab.assignment_id}`}>Submit my work</ButtonLink>
                <ButtonLink variant="primary" to={`/notebooks/${lab.lab_id}`}>
                  Open notebook
                </ButtonLink>
              </>
            }
          />
          <KpiRow>
            <Kpi label="Notebook" value={runtimeLabels[manifest.runtime]} detail={rungLabels[manifest.rung]} />
            <Kpi label="Uses the class model" value={usesClassModel(manifest)} />
            <Kpi label="Due" value={formatMoment(lab.due_at)} />
          </KpiRow>
          <p className="text-sm text-text">
            How this works: 1 Open the notebook. 2 Work through it. 3 Submit it for grading. You do not need a key: the
            studio signs you in to the model when you open the notebook.
          </p>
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
          <Panel title="Class">
            <p className="text-sm text-text">
              {lab.class_slot === null
                ? 'Self-paced: work on this lab any time before it is due.'
                : `Run this lab in class: ${describeSlot(lab.class_slot)}.`}
            </p>
          </Panel>
          <Panel title="Lab files" flush>
            {files.length === 0 ? (
              <div className="p-4">
                <EmptyState title="This lab has no files" detail="Ask your faculty member to check the lab files." />
              </div>
            ) : (
              <ul aria-label="Lab files">
                {files.map((name) => (
                  <li key={name} className="flex items-center justify-between gap-3 border-b border-line px-3.5 py-2.5 last:border-b-0">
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
