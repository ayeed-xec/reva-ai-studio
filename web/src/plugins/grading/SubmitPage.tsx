import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { executedNotebookUrl, myAssignmentQuery, type MyResult, type MySubmission } from './api';
import { ChecksTable, StatePill, limitText, scoreText, when } from './display';
import { SubmitForm } from './SubmitForm';

function LatestResult({ latest, result }: { latest: MySubmission; result: MyResult | null }) {
  return (
    <div className="flex flex-col gap-3">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        <StatePill state={latest.state} />
        <span className="text-muted">Submitted {when(latest.submitted_at)}</span>
        {latest.score === null ? null : <span className="font-semibold text-ink">Score {scoreText(latest.score)}</span>}
      </p>
      {latest.detail === null ? null : <p className="text-sm text-text">{latest.detail}</p>}
      {result === null ? (
        latest.state === 'queued' ? null : (
          <p className="text-sm text-muted">Your score appears here when your instructor releases the grades.</p>
        )
      ) : (
        <>
          <ChecksTable checks={result.checks} />
          {result.adjustments.map((adjustment) => (
            <p key={adjustment.at} className="text-sm text-text">
              Your instructor set the score to {adjustment.points} on {when(adjustment.at)}: {adjustment.reason}
            </p>
          ))}
        </>
      )}
      {latest.has_executed_notebook ? (
        <div>
          <ButtonLink to={executedNotebookUrl(latest.id, 'student')} reloadDocument download>
            Download the executed notebook
          </ButtonLink>
        </div>
      ) : null}
    </div>
  );
}

function History({ submissions }: { submissions: readonly MySubmission[] }) {
  return (
    <Table
      caption="Your submissions"
      rows={submissions}
      rowKey={(submission) => submission.id}
      columns={[
        { header: 'Submitted', cell: (submission) => when(submission.submitted_at) },
        { header: 'State', cell: (submission) => <StatePill state={submission.state} /> },
        { header: 'Score', numeric: true, cell: (submission) => scoreText(submission.score) },
      ]}
    />
  );
}

export default function SubmitPage() {
  const { assignmentId = '' } = useParams();
  const page = useQuery(myAssignmentQuery(assignmentId));
  return (
    <QueryStatus query={page} loading="Loading the assignment" failure="The assignment could not be loaded">
      {({ assignment, submissions, result }) => {
        const [latest] = submissions;
        return (
          <div className="flex flex-col gap-4">
            <PageHead
              title={assignment.title}
              subtitle="Upload your notebook. It is graded by running it again on the server, so only the code you wrote counts."
            />
            <KpiRow>
              <Kpi label="Worth" value={`${String(assignment.points_possible)} points`} />
              <Kpi label="Time limit for a run" value={limitText(assignment.time_limit_seconds)} />
              <Kpi
                label="Grades"
                value={assignment.released_at === null ? 'Not released' : `Released ${when(assignment.released_at)}`}
              />
            </KpiRow>
            <Panel title="Submit your notebook">
              <SubmitForm assignment={assignment.assignment_id} title={assignment.title} />
            </Panel>
            <Panel title="Latest result">
              {latest === undefined ? (
                <EmptyState title="Nothing submitted yet" detail="Your latest submission and its result appear here." />
              ) : (
                <LatestResult latest={latest} result={result} />
              )}
            </Panel>
            {submissions.length > 1 ? (
              <Panel title="Earlier submissions" flush>
                <History submissions={submissions} />
              </Panel>
            ) : null}
          </div>
        );
      }}
    </QueryStatus>
  );
}
