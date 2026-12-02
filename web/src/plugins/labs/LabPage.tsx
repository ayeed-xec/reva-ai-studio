import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { assignedFilePath, assignedLabQuery, type Manifest } from './api';
import { describeSlot, formatMoment, rungLabels, runtimeLabels } from './labels';

function usesClassModel(manifest: Manifest) {
  return manifest.rung === 'class_model' ? 'Yes' : 'No';
}

export default function LabPage() {
  const { assignmentId = '' } = useParams();
  const page = useQuery(assignedLabQuery(assignmentId));
  return (
    <QueryStatus query={page} loading="Loading the lab" failure="The lab could not be loaded">
      {({ lab, summary, manifest, files }) => (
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
