import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { liveClassQuery, liveRefreshMs } from './api';
import { AnswerLengthPanel, ClassFigures, StudentsPanel } from './LiveClassPanels';
import { formatPeriod } from './labels';

export default function LiveClassPage() {
  const { sessionId = '' } = useParams();
  const live = useQuery(liveClassQuery(sessionId));
  const session = live.data?.class_session;
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title={session === undefined ? 'Live class' : `Live class: ${session.name}`}
        subtitle={`Figures refresh on their own every ${String(liveRefreshMs / 1000)} seconds.`}
        actions={<ButtonLink to="/teaching/labs">Back to class sessions</ButtonLink>}
      />
      <QueryStatus query={live} loading="Loading the class" failure="The class could not be loaded">
        {(data) => (
          <>
            <p className="flex flex-wrap items-center gap-2 text-sm text-muted">
              {formatPeriod(data.class_session.starts_at, data.class_session.ends_at)}
              {data.running ? (
                <Pill tone="ok">Running now</Pill>
              ) : (
                <Pill tone="neutral">Not running now</Pill>
              )}
            </p>
            <ClassFigures live={data} />
            <StudentsPanel live={data} />
            <AnswerLengthPanel session={sessionId} live={data} />
          </>
        )}
      </QueryStatus>
    </div>
  );
}
