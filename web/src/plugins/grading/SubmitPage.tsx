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
import { ChecksTable, Feedback, LateBadge, StatePill, limitText, nextStep, scoreText, when } from './display';
import { SubmitForm } from './SubmitForm';

function LatestResult({
  latest,
  result,
  released,
}: {
  latest: MySubmission;
  result: MyResult | null;
  released: boolean;
}) {
  const hidden = latest.state === 'graded' && !released;
  const step = nextStep(latest.state);
  return (
    <div className="flex flex-col gap-3">
      <p className="flex flex-wrap items-center gap-2 text-sm">
        {hidden ? <span className="font-medium text-ink">Submitted, waiting for grades to be released</span> : <StatePill state={latest.state} />}
        <LateBadge late={latest.late} />
        <span className="text-muted">Submitted {when(latest.submitted_at)}</span>
        {latest.score === null ? null : <span className="font-semibold text-ink">Score {scoreText(latest.score)}</span>}
      </p>
      {latest.detail === null ? null : <p className="text-sm text-text">{latest.detail}</p>}
      {step === null ? null : <p className="text-sm font-medium text-ink">{step}</p>}
      {result === null ? (
        hidden ? (
          <p className="text-sm text-muted">Graded: your score is hidden until your instructor releases grades.</p>
        ) : null
      ) : (
        <>
          <Feedback feedback={result.feedback} />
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
            Download your notebook as the grader ran it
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
        {
          header: 'State',
          cell: (submission) => (
            <span className="flex items-center gap-2">
              <StatePill state={submission.state} />
              <LateBadge late={submission.late} />
            </span>
          ),
        },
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
      {({ assignment, extension, submissions, result }) => {
        const [latest] = submissions;
        const released = assignment.released_at !== null;
        return (
          <div className="flex flex-col gap-4">
            <PageHead
              title={assignment.title}
              subtitle="Submit your notebook. We run it again from the top, so make sure every cell runs in order."
              actions={
                <>
                  <ButtonLink to={`/labs/${assignmentId}`}>Back to the lab</ButtonLink>
                  <ButtonLink to={`/notebooks/${assignment.lab_id}`}>Open notebook</ButtonLink>
                </>
              }
            />
            <KpiRow>
              <Kpi
                label="Due"
                value={when(extension?.due_at ?? assignment.due_at)}
                detail={
                  extension === null
                    ? 'Work handed in later is accepted and marked Late.'
                    : `Your faculty gave you more time: ${extension.reason}`
                }
              />
              <Kpi label="Worth" value={`${String(assignment.points_possible)} points`} />
              <Kpi label="Run time allowed" value={limitText(assignment.time_limit_seconds)} />
              <Kpi label="Grades" value={released ? `Released ${when(assignment.released_at ?? '')}` : 'Not released yet'} />
            </KpiRow>
            <Panel title={latest === undefined ? 'Submit your notebook' : 'Submit again'}>
              <div className="flex flex-col gap-3">
                {latest === undefined ? null : (
                  <p className="text-sm text-muted">
                    Not happy with the result? Fix your notebook and submit it again. Your latest submission counts.
                  </p>
                )}
                <SubmitForm assignment={assignment.assignment_id} title={assignment.title} again={latest !== undefined} />
              </div>
            </Panel>
            <Panel title="Latest result">
              {latest === undefined ? (
                <EmptyState
                  title="Nothing submitted yet"
                  detail="Choose your notebook file above and press Submit my work. Your result appears here."
                />
              ) : (
                <LatestResult latest={latest} result={result} released={released} />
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
