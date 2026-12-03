import { useQuery } from '@tanstack/react-query';
import { Link, useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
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
        <div className="flex flex-col gap-4">
          <PageHead
            title={`${list.student_name ?? 'Student'}: ${list.lab_title}`}
            subtitle="Saved versions of this student's notebook. You can open them to read; only the student can restore one."
          />
          <Panel title="Versions" flush>
            {list.versions.length === 0 ? (
              <div className="p-4">
                <EmptyState
                  title="No versions yet"
                  detail="The student has not saved a version, submitted or stopped their notebook for this lab yet."
                />
              </div>
            ) : (
              <Table
                caption="Saved versions of the student's notebook, newest first"
                rows={list.versions}
                rowKey={(version) => version.id}
                columns={[
                  { header: 'Saved', cell: (version) => savedAt(version) },
                  { header: 'Note', cell: (version) => noteText(version) },
                  {
                    header: 'How',
                    cell: (version) => (
                      <Pill tone={kindLabels[version.kind].tone}>{kindLabels[version.kind].label}</Pill>
                    ),
                  },
                  { header: 'Size', cell: (version) => sizeText(version.bytes) },
                  {
                    header: 'Action',
                    cell: (version) => (
                      <Link
                        className="text-sm font-medium text-action"
                        to={`/notebooks/${labId}/students/${studentId}/versions/${version.id}`}
                      >
                        Open<span className="sr-only"> the version from {savedAt(version)}</span>
                      </Link>
                    ),
                  },
                ]}
              />
            )}
          </Panel>
        </div>
      )}
    </QueryStatus>
  );
}
