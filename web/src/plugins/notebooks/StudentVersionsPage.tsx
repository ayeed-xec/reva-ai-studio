import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { studentVersionsQuery } from './api';
import { kindLabels, noteText, savedAt, sizeText } from './versionLabels';

export default function StudentVersionsPage() {
  const { labId = '', studentId = '' } = useParams();
  const versions = useQuery(studentVersionsQuery(labId, studentId));
  return (
    <QueryStatus query={versions} loading="Loading the student's versions" failure="The versions could not be loaded">
      {(list) => (
        <>
          <PageHead
            title={`${list.student_name ?? 'Student'}: ${list.lab_title}`}
            subtitle="Open a saved version to read it; only the student can restore one."
          />
          {list.versions.length === 0 ? (
            <EmptyState
              title="No versions yet"
              detail="The student has not saved a version, submitted or stopped their notebook for this lab yet."
            />
          ) : (
            <Table
              caption="Saved versions of the student's notebook, newest first"
              rows={list.versions}
              rowKey={(version) => version.id}
              columns={[
                {
                  header: 'Saved',
                  cell: (version) => (
                    <span className="flex flex-col gap-0.5">
                      <span className="font-medium whitespace-nowrap text-ink">{savedAt(version)}</span>
                      <span className="text-muted">{sizeText(version.bytes)}</span>
                    </span>
                  ),
                },
                {
                  header: 'Note',
                  cell: (version) => (
                    <span className="flex flex-col gap-0.5">
                      <span>{noteText(version)}</span>
                      <span className="text-muted">
                        {version.kind === 'manual' ? 'Saved by the student' : kindLabels[version.kind].label}
                      </span>
                    </span>
                  ),
                },
                {
                  header: 'Action',
                  cell: (version) => (
                    <ButtonLink to={`/notebooks/${labId}/students/${studentId}/versions/${version.id}`}>
                      Open <span className="sr-only">the version from {savedAt(version)}</span>
                    </ButtonLink>
                  ),
                },
              ]}
            />
          )}
        </>
      )}
    </QueryStatus>
  );
}
