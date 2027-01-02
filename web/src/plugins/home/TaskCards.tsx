import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { courseOrder } from '../../shell/programme';
import { Kpi, KpiRow } from '../../ui/Kpi';
import type { PillTone } from '../../ui/Pill';
import { ErrorState, LoadingState } from '../../ui/states';
import { WarningLine } from '../../ui/WarningLine';
import { hoursAndMinutes, plural, urgencyOf, when } from './format';
import { homeQueries, type Schemas } from './homeQueries';
import { TaskCard, type TaskItem, type TaskSummary } from './TaskCard';
import { toReview } from './toReview';

const shown = 3;

function first<T>(rows: readonly T[]) {
  return rows.slice(0, shown);
}

function byTime<T>(at: (row: T) => string) {
  return (left: T, right: T) => new Date(at(left)).getTime() - new Date(at(right)).getTime();
}

function count(value: number) {
  return String(value);
}

export function RequestsCard() {
  const query = useQuery(homeQueries.approvals);
  return (
    <TaskCard
      title="Requests to approve"
      query={query}
      summarize={({ requests }): TaskSummary => {
        const waiting = requests.filter((request) => request.status === 'pending' || request.status === 'endorsed');
        return {
          tone: waiting.length === 0 ? 'ok' : 'warn',
          status: waiting.length === 0 ? 'All done' : `${count(waiting.length)} waiting`,
          headline:
            waiting.length === 0
              ? 'No one is waiting for GPU time.'
              : `${plural(waiting.length, 'person is', 'people are')} waiting for GPU time.`,
          items: first(waiting).map((request) => ({
            key: request.id,
            label: request.student_name,
            meta: `${count(request.hours)} h asked${request.batch === null ? '' : ` · ${request.batch}`}`,
            to: '/admin/requests',
            tone: request.status === 'endorsed' ? 'info' : 'neutral',
            flag: request.status === 'endorsed' ? 'Faculty agreed' : 'New',
          })),
          action: { label: 'Review requests', to: '/admin/requests' },
        };
      }}
    />
  );
}

function gpuUse(devices: readonly Schemas['GpuDeviceCard'][]) {
  const inUse = devices.filter((device) => device.use !== 'free' && device.use !== 'unknown');
  const serving = inUse.filter((device) => device.use === 'serving').length;
  return { inUse: inUse.length, serving, free: devices.length - inUse.length };
}

export function GpusCard() {
  const query = useQuery(homeQueries.gpus);
  return (
    <TaskCard
      title="GPUs right now"
      query={query}
      summarize={({ devices, problem }): TaskSummary => {
        const action = { label: 'Open GPU overview', to: '/admin/monitoring' };
        if (problem !== null && devices.length === 0) {
          return { tone: 'err', status: 'Cannot read', headline: problem, action };
        }
        if (devices.length === 0) {
          return { tone: 'warn', status: 'No GPUs', headline: 'No GPUs are reporting yet.', action };
        }
        const { inUse, serving, free } = gpuUse(devices);
        const servingNote = serving === 0 ? '' : ` (${plural(serving, 'serving a model', 'serving models')})`;
        return {
          tone: free === 0 ? 'warn' : 'ok',
          status: free === 0 ? 'All in use' : `${count(free)} free`,
          headline: `${count(inUse)} of ${count(devices.length)} in use${servingNote} · ${count(free)} free`,
          action,
        };
      }}
    />
  );
}

const alertNames: Readonly<Record<Schemas['AlertCard']['rule'], string>> = {
  gpu_temperature: 'GPU running hot',
  first_token_latency: 'Model answering slowly',
};

interface OpenAlert {
  item: TaskItem;
  warning: string;
}

function openAlerts(board: Schemas['AlertBoard']): OpenAlert[] {
  return [
    ...board.alerts
      .filter((alert) => alert.acknowledged_at === null)
      .map((alert) => ({
        item: {
          key: alert.id,
          label: alertNames[alert.rule],
          meta: `${alert.subject} · since ${when(alert.fired_at)}`,
          to: '/admin/monitoring#alerts',
        },
        warning: `${alertNames[alert.rule]} on ${alert.subject}`,
      })),
    ...board.cluster.map((alert) => ({
      item: {
        key: `${alert.name}-${alert.since ?? ''}-${alert.summary ?? ''}`,
        label: alert.summary ?? alert.name,
        meta: alert.since === null ? 'Cluster alert' : `Cluster alert · since ${when(alert.since)}`,
        to: '/admin/monitoring#alerts',
      },
      warning: alert.summary ?? alert.name,
    })),
  ];
}

export function HomeWarnings() {
  const query = useQuery(homeQueries.alerts);
  if (query.data === undefined) {
    return null;
  }
  return <WarningLine warnings={openAlerts(query.data).map((alert) => alert.warning)} to="/admin/monitoring#alerts" />;
}

export function EmailWarning() {
  const query = useQuery(homeQueries.mail);
  if (query.data?.email_ready !== false) {
    return null;
  }
  return (
    <WarningLine
      warnings={['Email is not set up, so nobody receives email notifications. Ask IT to set it up in the server configuration file']}
      to="/admin/notifications/deliveries"
      label="See sent notifications"
    />
  );
}

export function BackupWarning() {
  const warning = useQuery(homeQueries.backups).data?.warning ?? null;
  if (warning === null) {
    return null;
  }
  return <WarningLine warnings={[warning]} to="/admin/backups" label="Open backups" />;
}

export function AlertsCard() {
  const query = useQuery(homeQueries.alerts);
  return (
    <TaskCard
      title="Alerts"
      query={query}
      summarize={(board): TaskSummary => {
        const open = openAlerts(board);
        return {
          tone: open.length === 0 ? 'ok' : 'err',
          status: open.length === 0 ? 'All clear' : `${count(open.length)} firing`,
          headline: open.length === 0 ? 'Nothing needs a look.' : `${plural(open.length, 'alert needs', 'alerts need')} a look.`,
          items: first(open).map((alert) => alert.item),
          action: { label: 'See alerts', to: '/admin/monitoring#alerts' },
        };
      }}
    />
  );
}

const connectionNames: Readonly<Record<Schemas['ConnectionName'], string>> = {
  cluster: 'GPU cluster',
  student_router: 'Student model server',
  researcher_router: 'Research model server',
  prometheus: 'GPU measurements',
  alertmanager: 'Alert sender',
  hugging_face: 'Hugging Face',
};

function connectionProblem(card: Schemas['ConnectionCard']) {
  if (card.connection === 'hugging_face' && card.address_from === 'missing') {
    return null;
  }
  if (card.address_from === 'missing') {
    return 'No address saved';
  }
  if (card.token !== null && card.token.from === 'missing') {
    return 'No access token saved';
  }
  return null;
}

export function ConnectionsCard() {
  const query = useQuery(homeQueries.connections);
  return (
    <TaskCard
      title="Connections"
      query={query}
      summarize={({ cards }): TaskSummary => {
        const failing = cards.flatMap((card) => {
          const problem = connectionProblem(card);
          return problem === null ? [] : [{ card, problem }];
        });
        return {
          tone: failing.length === 0 ? 'ok' : 'err',
          status: failing.length === 0 ? 'All set' : `${count(failing.length)} to fix`,
          headline:
            failing.length === 0
              ? 'Every connection the studio needs is set up.'
              : `${plural(failing.length, 'connection needs', 'connections need')} your attention.`,
          items: first(failing).map(({ card, problem }) => ({
            key: card.connection,
            label: connectionNames[card.connection],
            meta: problem,
            to: '/admin/settings/connections',
          })),
          action: { label: 'Open connections', to: '/admin/settings/connections' },
        };
      }}
    />
  );
}

export function MonitoringChecksCard() {
  const query = useQuery(homeQueries.clusterChecks);
  return (
    <TaskCard
      title="Monitoring checks"
      query={query}
      summarize={({ checks }): TaskSummary => {
        const failing = checks.filter((check) => check.silent > 0 || check.last_error !== null);
        return {
          tone: failing.length === 0 ? 'ok' : 'err',
          status: failing.length === 0 ? 'Passing' : `${count(failing.length)} failing`,
          headline:
            failing.length === 0
              ? 'Monitoring hears from every source.'
              : `${plural(failing.length, 'source has', 'sources have')} gone quiet or failed.`,
          items: first(failing).map((check) => ({
            key: check.source,
            label: check.source,
            meta: check.last_error ?? `${count(check.silent)} not answering`,
            to: '/clusterops/alerts',
          })),
          action: { label: 'Open the cluster console', to: '/clusterops' },
        };
      }}
    />
  );
}

export function TrainingQueueCard() {
  const query = useQuery(homeQueries.trainingQueue);
  return (
    <TaskCard
      title="Training queue"
      query={query}
      summarize={({ jobs, free_shares: freeShares }): TaskSummary => ({
        tone: jobs.length === 0 ? 'ok' : 'info',
        status: jobs.length === 0 ? 'Empty' : `${count(jobs.length)} waiting`,
        headline:
          jobs.length === 0
            ? 'No training jobs are waiting.'
            : `${plural(jobs.length, 'job is', 'jobs are')} waiting${freeShares === null ? '' : `, ${plural(freeShares, 'GPU share', 'GPU shares')} free`}.`,
        items: first(jobs).map((job) => ({
          key: job.id,
          label: job.name,
          meta: `${job.researcher} · ${job.reason}`,
          to: '/admin/training-queue',
        })),
        action: { label: 'Open training queue', to: '/admin/training-queue' },
      })}
    />
  );
}

export function GradingCard() {
  const query = useQuery(homeQueries.gradingQueue);
  return (
    <TaskCard
      title="Work to grade"
      query={query}
      summarize={({ assignments }): TaskSummary => {
        const waiting = assignments.filter((assignment) => toReview(assignment) > 0).sort(byTime((row) => row.due_at));
        const total = waiting.reduce((sum, assignment) => sum + toReview(assignment), 0);
        return {
          tone: total === 0 ? 'ok' : 'warn',
          status: total === 0 ? 'All graded' : `${count(total)} to review`,
          headline:
            total === 0 ? 'Nothing is waiting for a grade.' : `${plural(total, 'submission is', 'submissions are')} waiting for you.`,
          items: first(waiting).map((assignment) => ({
            key: assignment.assignment_id,
            label: assignment.title,
            meta: `${count(toReview(assignment))} to review · due ${when(assignment.due_at)}`,
            to: `/grading/review/${assignment.assignment_id}`,
          })),
          action: { label: 'Open grading', to: '/grading/review' },
        };
      }}
    />
  );
}

export function LabsToPublishCard({ libraryOpen }: { libraryOpen: boolean }) {
  const query = useQuery(homeQueries.authoredLabs);
  return (
    <TaskCard
      title="Labs to publish"
      query={query}
      summarize={({ labs }): TaskSummary => {
        const drafts = labs.filter((lab) => !lab.latest_published);
        if (labs.length === 0) {
          return {
            tone: 'info',
            status: 'No labs yet',
            headline: 'You have no labs yet. Start from a ready-made one.',
            action: libraryOpen
              ? { label: 'Pick a lab from the library', to: '/teaching/library' }
              : { label: 'Build a lab', to: '/teaching/labs' },
          };
        }
        return {
          tone: drafts.length === 0 ? 'ok' : 'warn',
          status: drafts.length === 0 ? 'All published' : plural(drafts.length, 'draft', 'drafts'),
          headline:
            drafts.length === 0
              ? 'Every lab you built is published.'
              : `${plural(drafts.length, 'lab has', 'labs have')} changes students cannot see yet.`,
          items: first(drafts).map((lab) => ({
            key: lab.id,
            label: lab.title,
            meta: `Version ${count(lab.latest_version)} is a draft`,
            to: `/teaching/labs/${lab.id}`,
          })),
          action: { label: 'Open my labs', to: '/teaching/labs' },
        };
      }}
    />
  );
}

export function NextClassCard() {
  const query = useQuery(homeQueries.classSlots);
  return (
    <TaskCard
      title="Next class"
      query={query}
      summarize={({ class_slots: slots }): TaskSummary => {
        const now = Date.now();
        const coming = slots.filter((slot) => new Date(slot.ends_at).getTime() > now).sort(byTime((slot) => slot.starts_at));
        const [next] = coming;
        if (next === undefined) {
          return {
            tone: 'neutral',
            status: 'None booked',
            headline: 'No class is booked. Add one when you publish a lab.',
            action: { label: 'Open my labs', to: '/teaching/labs' },
          };
        }
        const live = new Date(next.starts_at).getTime() <= now;
        return {
          tone: live ? 'ok' : 'info',
          status: live ? 'On now' : 'Coming up',
          headline: `${next.name}, ${when(next.starts_at)}`,
          items: first(coming.slice(1)).map((slot) => ({
            key: slot.id,
            label: slot.name,
            meta: when(slot.starts_at),
            to: `/teaching/class-sessions/${slot.id}/live`,
          })),
          action: {
            label: live ? 'Open the live class' : 'Open the class page',
            to: `/teaching/class-sessions/${next.id}/live`,
          },
        };
      }}
    />
  );
}

export function EndorsementsCard() {
  const query = useQuery(homeQueries.endorsements);
  return (
    <TaskCard
      title="GPU time requests"
      query={query}
      summarize={({ requests }): TaskSummary => {
        const waiting = requests.filter((request) => request.status === 'pending');
        return {
          tone: waiting.length === 0 ? 'ok' : 'warn',
          status: waiting.length === 0 ? 'All done' : `${count(waiting.length)} waiting`,
          headline:
            waiting.length === 0
              ? 'No student is waiting for you to agree to GPU time.'
              : `${plural(waiting.length, 'student is', 'students are')} waiting for you to agree.`,
          items: first(waiting).map((request) => ({
            key: request.id,
            label: request.student_name,
            meta: `${count(request.hours)} h · ${request.reason}`,
            to: '/endorse-hours',
          })),
          action: { label: 'Review requests', to: '/endorse-hours' },
        };
      }}
    />
  );
}

const urgencyFlags: Readonly<Record<string, { flag: string; tone: PillTone } | undefined>> = {
  late: { flag: 'Late', tone: 'err' },
  soon: { flag: 'Due soon', tone: 'warn' },
};

function labItem(lab: Schemas['AssignedLab'], now: number): TaskItem {
  return {
    key: lab.assignment_id,
    label: lab.title,
    meta: `Due ${when(lab.due_at)} · ${lab.batch_name}`,
    to: `/labs/${lab.assignment_id}`,
    lab: lab.lab_id,
    ...urgencyFlags[urgencyOf(lab.due_at, now)],
  };
}

function labsTone(todo: number, late: number): PillTone {
  if (late > 0) {
    return 'err';
  }
  return todo === 0 ? 'ok' : 'warn';
}

export function MyLabsCard() {
  const query = useQuery(homeQueries.assignedLabs);
  return (
    <TaskCard
      title="My labs"
      query={query}
      summarize={({ labs }): TaskSummary => {
        const now = Date.now();
        const todo = labs.filter((lab) => lab.status === 'not_started').sort(courseOrder);
        const late = todo.filter((lab) => urgencyOf(lab.due_at, now) === 'late').length;
        if (labs.length === 0) {
          return {
            tone: 'neutral',
            status: 'None yet',
            headline: 'Your faculty has not published a lab to your batch yet.',
            action: { label: 'Open my labs', to: '/labs' },
          };
        }
        return {
          tone: labsTone(todo.length, late),
          status: todo.length === 0 ? 'All handed in' : `${count(todo.length)} to do`,
          headline:
            todo.length === 0 ? 'You have handed in every lab.' : `${plural(todo.length, 'lab is', 'labs are')} waiting for you.`,
          items: first(todo).map((lab) => labItem(lab, now)),
          action: { label: 'Open my labs', to: '/labs' },
        };
      }}
    />
  );
}

export function MyGpuTimeCard() {
  const query = useQuery(homeQueries.myGrants);
  return (
    <TaskCard
      title="My GPU time"
      query={query}
      summarize={({ balance, requests }): TaskSummary => {
        const asking = requests.filter((request) => request.status === 'pending' || request.status === 'endorsed').length;
        const left = balance.remaining_minutes;
        const never = balance.granted_minutes === 0;
        const until = balance.next_expiry === null ? '' : `, until ${when(balance.next_expiry)}`;
        return {
          tone: never ? 'neutral' : left === 0 ? 'warn' : 'ok',
          status: never ? 'No GPU hours' : left === 0 ? 'None left' : `${hoursAndMinutes(left)} left`,
          headline: never
            ? 'No GPU hours. You only need hours for project work outside class.'
            : left === 0
              ? 'You have used all your GPU time. Ask for more if your work needs it.'
              : `You have ${hoursAndMinutes(left)} of GPU time left${until}.`,
          items:
            asking === 0
              ? []
              : [
                  {
                    key: 'asking',
                    label: `${plural(asking, 'request', 'requests')} waiting for a decision`,
                    meta: 'Your faculty and the AI Lab administrators decide',
                    to: '/gpu-hours',
                  },
                ],
          action: { label: never ? 'Ask for GPU time' : 'Ask for more GPU time', to: '/gpu-hours' },
        };
      }}
    />
  );
}

export function MyGradesCard() {
  const query = useQuery(homeQueries.myGrades);
  return (
    <TaskCard
      title="My grades"
      query={query}
      summarize={({ assignments }): TaskSummary => {
        const graded = assignments
          .flatMap((assignment) => {
            const score = assignment.latest?.score;
            return assignment.released_at === null || score === undefined || score === null
              ? []
              : [{ assignment, released: assignment.released_at, score }];
          })
          .sort(byTime((row) => row.released))
          .reverse();
        return {
          tone: 'neutral',
          status: graded.length === 0 ? 'None yet' : `${count(graded.length)} graded`,
          headline: graded.length === 0 ? 'No grades have been released yet.' : 'Your latest grades.',
          items: first(graded).map(({ assignment, score }) => ({
            key: assignment.assignment_id,
            label: assignment.title,
            meta: `${count(score.points)} of ${count(score.points_possible)} points`,
            to: `/grading/assignments/${assignment.assignment_id}`,
          })),
          action: { label: 'See all my grades', to: '/grading' },
        };
      }}
    />
  );
}

const bookingStates: Partial<Record<Schemas['BookingState'], string>> = {
  active: 'In use now',
  confirmed: 'Booked',
  standby: 'On standby',
};

export function MyBookingsCard() {
  const query = useQuery(homeQueries.researchBoard);
  return (
    <TaskCard
      title="My GPU bookings"
      query={query}
      summarize={({ bookings, available_minutes: available }): TaskSummary => {
        const coming = bookings
          .flatMap((booking) => {
            const flag = bookingStates[booking.state];
            return flag === undefined ? [] : [{ booking, flag }];
          })
          .sort(byTime((row) => row.booking.starts_at ?? row.booking.created_at));
        if (available === 0 && coming.length === 0) {
          return {
            tone: 'neutral',
            status: 'No GPU hours',
            headline: 'You need GPU hours before you can book. Ask the AI Lab administrators.',
            items: [],
            action: { label: 'Open GPU booking', to: '/research' },
          };
        }
        return {
          tone: coming.length === 0 ? 'neutral' : 'info',
          status: coming.length === 0 ? 'None booked' : `${count(coming.length)} booked`,
          headline:
            coming.length === 0
              ? `Nothing booked. You have ${hoursAndMinutes(available)} of GPU hours to book.`
              : `You have ${hoursAndMinutes(available)} of GPU hours left to book.`,
          items: first(coming).map(({ booking, flag }) => ({
            key: booking.id,
            label: booking.starts_at === null ? 'Waiting for a free GPU' : when(booking.starts_at),
            meta: booking.ends_at === null ? 'No end time yet' : `Until ${when(booking.ends_at)}`,
            to: '/research',
            tone: booking.state === 'active' ? 'ok' : 'neutral',
            flag,
          })),
          action: { label: 'Book a GPU', to: '/research' },
        };
      }}
    />
  );
}

export function MyJobsCard() {
  const query = useQuery(homeQueries.myJobs);
  return (
    <TaskCard
      title="My training jobs"
      query={query}
      summarize={({ jobs }): TaskSummary => {
        const live = jobs.filter((job) => job.state === 'waiting' || job.state === 'running');
        const running = live.filter((job) => job.state === 'running').length;
        return {
          tone: live.length === 0 ? 'neutral' : 'info',
          status: live.length === 0 ? 'None running' : `${count(running)} running`,
          headline:
            live.length === 0
              ? 'No training job is running or waiting.'
              : `${plural(running, 'job is', 'jobs are')} running, ${count(live.length - running)} waiting.`,
          items: first(live).map((job) => ({
            key: job.id,
            label: job.name,
            meta: job.state === 'running' ? 'Running now' : (job.waiting_reason ?? 'Waiting for a GPU share'),
            to: '/experiments',
            tone: job.state === 'running' ? 'ok' : 'neutral',
            flag: job.state === 'running' ? 'Running' : `#${count(job.position ?? 1)} in line`,
          })),
          action: { label: 'Open training jobs', to: '/experiments' },
        };
      }}
    />
  );
}

const runStates: Readonly<Record<Schemas['FinetuneRunState'], { flag: string; tone: PillTone }>> = {
  waiting: { flag: 'Waiting', tone: 'neutral' },
  starting: { flag: 'Starting', tone: 'info' },
  running: { flag: 'Running', tone: 'info' },
  succeeded: { flag: 'Finished', tone: 'ok' },
  failed: { flag: 'Failed', tone: 'err' },
  stopped: { flag: 'Stopped', tone: 'neutral' },
};

function canStartRun(options: Schemas['FinetuneRunOptions']) {
  if (options.class !== null) {
    return true;
  }
  return options.scope === 'research' && (options.bookings.length > 0 || options.aidaptiv !== null);
}

export function MyRunsCard() {
  const query = useQuery(homeQueries.myRuns);
  const options = useQuery(homeQueries.runOptions).data;
  if (options !== undefined && !canStartRun(options) && query.data?.runs.length === 0) {
    return null;
  }
  return (
    <TaskCard
      title="My fine-tune runs"
      query={query}
      summarize={({ runs }): TaskSummary => {
        const active = runs.filter((run) => run.state === 'waiting' || run.state === 'starting' || run.state === 'running');
        const recent = [...runs].sort(byTime((run) => run.started_at)).reverse();
        return {
          tone: active.length === 0 ? 'neutral' : 'info',
          status: active.length === 0 ? 'None running' : `${count(active.length)} running`,
          headline: runs.length === 0 ? 'You have not fine-tuned a model yet.' : 'Your latest runs.',
          items: first(recent).map((run) => ({
            key: run.id,
            label: run.name,
            meta: `${run.base_model} · started ${when(run.started_at)}`,
            to: `/finetune/runs/${run.id}`,
            ...runStates[run.state],
          })),
          action:
            runs.length === 0
              ? { label: 'Start a fine-tune run', to: '/finetune/new' }
              : { label: 'Open fine-tune', to: '/finetune' },
        };
      }}
    />
  );
}

export function StudioAtAGlance() {
  const query = useQuery(homeQueries.insights);
  return (
    <div className="flex flex-col gap-2">
      {query.data !== undefined ? (
        <KpiRow>
          <Kpi label="Active people" value={count(query.data.totals.active_users)} />
          <Kpi label="Sign-ins" value={count(query.data.totals.sessions)} />
          <Kpi label="GPU-hours" value={query.data.totals.gpu_hours.toFixed(1)} />
          <Kpi label="Model requests" value={count(query.data.totals.requests)} />
        </KpiRow>
      ) : query.isError ? (
        <ErrorState
          title="The figures could not be loaded"
          detail="Check your network connection, then try again."
          onRetry={() => {
            void query.refetch();
          }}
        />
      ) : (
        <LoadingState label="Loading the figures…" />
      )}
      <p className="flex flex-wrap gap-x-4 text-sm text-muted">
        <span>Last 7 days, from the Insights figures.</span>
        <Link to="/insights?tab=summary" className="font-medium text-action underline-offset-2 hover:underline">
          Read the weekly summary
        </Link>
        <Link to="/insights" className="font-medium text-action underline-offset-2 hover:underline">
          Open Insights
        </Link>
      </p>
    </div>
  );
}
