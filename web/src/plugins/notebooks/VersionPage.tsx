import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { studentVersionQuery, versionQuery, type NotebookVersionPage } from './api';
import { NotebookCells } from './NotebookCells';
import { kindLabels, noteText, savedAt } from './versionLabels';

function VersionView({ page, back, backLabel }: { page: NotebookVersionPage; back: string; backLabel: string }) {
  const { version } = page;
  const kind = kindLabels[version.kind];
  const kept = version.kind === 'manual' && page.student_name !== null ? 'Saved by the student' : kind.label;
  const whose = page.student_name === null ? '' : `${page.student_name}, `;
  return (
    <>
      <PageHead
        title={`${page.lab_title}: version from ${savedAt(version)}`}
        subtitle={`${whose}${noteText(version)}. Read only: nothing you do here changes the notebook.`}
        actions={<ButtonLink to={back}>{backLabel}</ButtonLink>}
      />
      <p className="flex flex-wrap items-center gap-2 text-sm text-text">
        <Pill tone={kind.tone}>{kept}</Pill>
        <span className="min-w-0 break-all text-muted">{version.file_name}</span>
      </p>
      <NotebookCells cells={page.cells} />
    </>
  );
}

export function StudentVersionPage() {
  const { labId = '', studentId = '', versionId = '' } = useParams();
  const page = useQuery(studentVersionQuery(labId, studentId, versionId));
  return (
    <QueryStatus query={page} loading="Loading the version" failure="This version could not be loaded">
      {(found) => (
        <VersionView
          page={found}
          back={`/notebooks/${labId}/students/${studentId}`}
          backLabel="Back to the student's versions"
        />
      )}
    </QueryStatus>
  );
}

export default function VersionPage() {
  const { labId = '', versionId = '' } = useParams();
  const page = useQuery(versionQuery(labId, versionId));
  return (
    <QueryStatus query={page} loading="Loading the version" failure="This version could not be loaded">
      {(found) => <VersionView page={found} back={`/notebooks/${labId}`} backLabel="Back to my notebook" />}
    </QueryStatus>
  );
}
