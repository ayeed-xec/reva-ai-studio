import { useQuery } from '@tanstack/react-query';
import { useParams, useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { libraryComparisonQuery, type LibraryComparison } from './libraryApi';
import { libraryLabPath, versionParam } from './libraryLabels';

function FileLine({ label, changed }: { label: string; changed: boolean }) {
  return (
    <li className="flex items-center justify-between gap-3 border-b border-line px-3.5 py-2 last:border-b-0">
      <span>{label}</span>
      {changed ? <Pill tone="info">Changed</Pill> : <Pill tone="neutral">Unchanged</Pill>}
    </li>
  );
}

function Comparison({ comparison }: { comparison: LibraryComparison }) {
  const from = `Version ${String(comparison.from)}`;
  const to = `Version ${String(comparison.to)}`;
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title={`What changed in ${comparison.title}`}
        subtitle={`${comparison.id} · library version ${String(comparison.from)} compared with version ${String(comparison.to)}`}
        actions={
          <>
            <ButtonLink to={libraryLabPath(comparison.id, comparison.from)}>{`Preview version ${String(comparison.from)}`}</ButtonLink>
            <ButtonLink to={libraryLabPath(comparison.id, comparison.to)}>{`Preview version ${String(comparison.to)}`}</ButtonLink>
          </>
        }
      />
      <Panel title="Lab details" flush={comparison.changes.length > 0}>
        {comparison.changes.length === 0 ? (
          <p className="text-sm text-muted">The lab details are the same in both versions.</p>
        ) : (
          <div className="p-4">
            <Table
              caption="Changed lab details"
              rows={comparison.changes}
              rowKey={(change) => change.field}
              columns={[
                { header: 'Detail', cell: (change) => <span className="font-semibold">{change.field}</span> },
                { header: from, cell: (change) => <span className="whitespace-pre-wrap">{change.before}</span> },
                { header: to, cell: (change) => <span className="whitespace-pre-wrap">{change.after}</span> },
              ]}
            />
          </div>
        )}
      </Panel>
      <Panel title="Files" flush>
        <ul aria-label="Files" className="text-sm text-text">
          <FileLine label="Starter notebook" changed={comparison.starter_changed} />
          <FileLine label="Solution notebook" changed={comparison.solution_changed} />
          <FileLine label="Hidden grading checks" changed={comparison.checks_changed} />
        </ul>
      </Panel>
      <Panel title="Your labs are not changed">
        <div className="flex flex-col gap-3 text-sm text-text">
          <p>
            Nothing is overwritten. A lab you copied from the library stays exactly as it is, including what your
            students already have.
          </p>
          <p>To adopt version {comparison.to}, either:</p>
          <ul className="list-disc pl-5">
            <li>open your lab, start a new version, and upload the new files there, or</li>
            <li>use library version {comparison.to} as a new lab.</li>
          </ul>
          <div className="flex flex-wrap gap-2">
            <ButtonLink to="/teaching/labs">Your labs</ButtonLink>
            <ButtonLink variant="primary" to={libraryLabPath(comparison.id, comparison.to)}>
              {`Use version ${String(comparison.to)} as a new lab`}
            </ButtonLink>
          </div>
        </div>
      </Panel>
    </div>
  );
}

export default function LibraryComparePage() {
  const { libraryId = '' } = useParams();
  const [search] = useSearchParams();
  const from = versionParam(search.get('from'));
  const to = versionParam(search.get('to'));
  const versions = from === null || to === null ? null : { from, to };
  const comparison = useQuery(libraryComparisonQuery(libraryId, versions));
  if (versions === null) {
    return (
      <EmptyState
        title="Choose two versions to compare"
        detail="This address does not say which library versions to compare. Open the lab in the library and pick a version there."
        action={<ButtonLink to={libraryLabPath(libraryId)}>Open the lab in the library</ButtonLink>}
      />
    );
  }
  return (
    <QueryStatus query={comparison} loading="Comparing the versions" failure="The versions could not be compared">
      {(answer) => <Comparison comparison={answer} />}
    </QueryStatus>
  );
}
