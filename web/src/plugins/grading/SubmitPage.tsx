import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { formatDate } from '../../ui/formatDate';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { SplitLayout } from '../../ui/SplitLayout';
import { Table } from '../../ui/Table';
import { executedNotebookUrl, myAssignmentQuery, type GradingHead, type MyResult, type MySubmission } from './api';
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
    <div className="flex flex-col gap-5">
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
          {result.checks.length === 0 ? null : (
            <div className="-mx-6">
              <ChecksTable checks={result.checks} />
            </div>
          )}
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
            Download graded notebook
          </ButtonLink>
        </div>
      ) : null}
    </div>
  );
}

function History({ submissions }: { submissions: readonly MySubmission[] }) {
  return (
    <Table
      caption="Your earlier submissions"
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

function Facts({ assignment }: { assignment: GradingHead }) {
  const facts = [
    { label: 'Worth', value: `${String(assignment.points_possible)} points` },
    { label: 'Run time allowed', value: limitText(assignment.time_limit_seconds) },
    {
      label: 'Grades',
      value: assignment.released_at === null ? 'Not released yet' : `Released ${formatDate(assignment.released_at)}`,
    },
    { label: 'Late work', value: 'Accepted and marked Late' },
  ];
  return (
    <dl className="flex flex-col gap-4">
      {facts.map((fact) => (
        <div key={fact.label} className="flex flex-col gap-0.5">
          <dt className="text-sm text-muted">{fact.label}</dt>
          <dd className="text-base font-medium text-ink">{fact.value}</dd>
        </div>
      ))}
    </dl>
  );
}

export default function SubmitPage() {
  const { assignmentId = '' } = useParams();
  const page = useQuery(myAssignmentQuery(assignmentId));
  const [now] = useState(() => Date.now());
  return (
    <QueryStatus query={page} loading="Loading the assignment" failure="The assignment could not be loaded">
      {({ assignment, extension, submissions, result }) => {
        const [latest, ...earlier] = submissions;
        const due = `Due ${when(extension?.due_at ?? assignment.due_at)}`;
        return (
          <>
            <PageHead
              title={assignment.title}
              subtitle={extension === null ? due : `${due}. Your faculty gave you more time: ${extension.reason}`}
              actions={
                <>
                  <ButtonLink to={`/labs/${assignmentId}`}>Back to the lab</ButtonLink>
                  <ButtonLink to={`/notebooks/${assignment.lab_id}`}>Open notebook</ButtonLink>
                </>
              }
            />
            <SplitLayout aside={<Facts assignment={assignment} />}>
              {latest === undefined ? null : (
                <Panel title="Latest result">
                  <LatestResult latest={latest} result={result} released={assignment.released_at !== null} />
                </Panel>
              )}
              <Panel
                title={latest === undefined ? 'Submit your notebook' : 'Submit again'}
                description={
                  latest === undefined
                    ? 'We run it again from the top, so make sure every cell runs in order.'
                    : 'Your latest submission counts. We run it again from the top, so make sure every cell runs in order.'
                }
              >
                <SubmitForm assignment={assignment.assignment_id} title={assignment.title} latest={latest} late={Date.parse(extension?.due_at ?? assignment.due_at) < now} />
              </Panel>
              {earlier.length === 0 ? null : (
                <Panel title="Earlier submissions" flush>
                  <History submissions={earlier} />
                </Panel>
              )}
            </SplitLayout>
          </>
        );
      }}
    </QueryStatus>
  );
}
