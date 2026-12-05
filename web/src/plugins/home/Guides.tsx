import { useQuery } from '@tanstack/react-query';
import { useId, useState } from 'react';
import { Link } from 'react-router';
import { NoBatchState, useHasNoBatch } from '../../shell/NoBatch';
import { adminContactQuery } from '../../shell/useRights';
import { ButtonLink } from '../../ui/Button';
import { Pill } from '../../ui/Pill';
import { Skeleton } from '../../ui/states';
import { urgencyOf, when } from './format';
import { homeQueries } from './homeQueries';

export interface GuideStep {
  title: string;
  detail: string;
  done: boolean;
  to: string;
  action: string;
}

interface StepGuideProps {
  title: string;
  lead: string;
  steps: readonly GuideStep[] | null;
}

function markLook(done: boolean, next: boolean) {
  if (done) {
    return 'border-ok bg-ok text-bg';
  }
  return next ? 'border-action bg-tint text-action' : 'border-line-strong bg-bg text-muted';
}

function stepNote(done: boolean, next: boolean) {
  if (done) {
    return ' (done)';
  }
  return next ? ' (next step)' : '';
}

function progressNote(finished: number, total: number) {
  if (finished === total) {
    return 'All steps done';
  }
  return finished === 0 ? `${String(total)} steps` : `${String(finished)} of ${String(total)} done`;
}

export function StepGuide({ title, lead, steps }: StepGuideProps) {
  const titleId = useId();
  if (steps === null) {
    return (
      <section aria-labelledby={titleId} className="rounded-box border border-line bg-bg p-4 shadow-card">
        <h3 id={titleId} className="text-base font-semibold text-ink">
          {title}
        </h3>
        <div role="status" className="mt-3 flex flex-col gap-2">
          <span className="sr-only">{`Loading ${title.toLowerCase()}`}</span>
          <Skeleton className="h-5 w-2/3" />
          <Skeleton className="h-5 w-1/2" />
        </div>
      </section>
    );
  }
  const finished = steps.filter((step) => step.done).length;
  const nextIndex = steps.findIndex((step) => !step.done);
  return (
    <section aria-labelledby={titleId} className="rounded-box border border-line bg-bg p-4 shadow-card">
      <header className="flex flex-wrap items-start justify-between gap-2">
        <div>
          <h3 id={titleId} className="text-base font-semibold text-ink">
            {title}
          </h3>
          <p className="mt-0.5 text-sm text-muted">{lead}</p>
        </div>
        <Pill tone={nextIndex === -1 ? 'ok' : 'info'}>
          {progressNote(finished, steps.length)}
        </Pill>
      </header>
      <ol className="mt-4 grid gap-3 md:grid-cols-[repeat(auto-fit,minmax(200px,1fr))]">
        {steps.map((step, index) => {
          const next = index === nextIndex;
          return (
            <li
              key={step.title}
              aria-current={next ? 'step' : undefined}
              className={`flex flex-col gap-2 rounded-box border p-3 ${next ? 'border-action bg-tint' : 'border-line bg-bg'}`}
            >
              <div className="flex items-center gap-2.5">
                <span
                  aria-hidden="true"
                  className={`flex size-7 shrink-0 items-center justify-center rounded-pill border-2 text-xs font-bold ${markLook(step.done, next)}`}
                >
                  {step.done ? '✓' : String(index + 1)}
                </span>
                <span className="text-sm font-semibold text-ink">
                  {step.title}
                  <span className="sr-only">{stepNote(step.done, next)}</span>
                </span>
              </div>
              <p className="text-xs text-muted">{step.detail}</p>
              <div className="mt-auto">
                {next ? (
                  <ButtonLink variant="primary" to={step.to}>
                    {step.action}
                  </ButtonLink>
                ) : (
                  <Link to={step.to} className="text-sm font-medium text-action">
                    {step.action}
                  </Link>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </section>
  );
}

const stepCounts = ['No', 'One', 'Two', 'Three', 'Four', 'Five', 'Six', 'Seven'];

export function ClassSetupGuide({ signInOpen = false }: { signInOpen?: boolean }) {
  const users = useQuery(homeQueries.users);
  const batches = useQuery(homeQueries.batches);
  const contact = useQuery(adminContactQuery);
  const signIn = useQuery({ ...homeQueries.signIn, enabled: signInOpen });
  if (users.isError || batches.isError) {
    return null;
  }
  if (users.data === undefined || batches.data === undefined) {
    return <StepGuide title="Set up a class" lead="" steps={null} />;
  }
  const { cohorts } = batches.data;
  const withoutStudents = cohorts.find((cohort) => cohort.enrolled === 0) ?? cohorts.at(0);
  const withoutFaculty = cohorts.find((cohort) => cohort.faculty.length === 0) ?? cohorts.at(0);
  const steps: GuideStep[] = [
    {
      title: 'Add people',
      detail: 'Add the faculty and students who will use the studio, or let them sign in with their REVA account.',
      done: users.data.users.length > 1,
      to: '/admin/users',
      action: 'Open people',
    },
    {
      title: 'Create a batch',
      detail: 'A batch is one class of students, such as a section of a course.',
      done: cohorts.length > 0,
      to: '/admin/batches',
      action: 'Create a batch',
    },
    {
      title: 'Import students',
      detail: 'Upload the class list so every student in the batch gets their labs.',
      done: cohorts.some((cohort) => cohort.enrolled > 0),
      to: withoutStudents === undefined ? '/admin/batches' : `/admin/batches/${withoutStudents.id}`,
      action: 'Import students',
    },
    {
      title: 'Assign faculty',
      detail: 'Choose who teaches the batch, so they can publish labs and grade work.',
      done: cohorts.some((cohort) => cohort.faculty.length > 0),
      to: withoutFaculty === undefined ? '/admin/batches' : `/admin/batches/${withoutFaculty.id}`,
      action: 'Assign faculty',
    },
    {
      title: 'Fill in the help contact',
      detail: 'Say how people reach the AI Lab administrators, such as an email address or a room. It shows on every page and wherever someone is refused.',
      done: typeof contact.data === 'string' && contact.data !== '',
      to: '/admin/settings',
      action: 'Fill in the help contact',
    },
    ...(signIn.data === undefined
      ? []
      : [
          {
            title: 'Name an emergency administrator',
            detail:
              'Someone who can still sign in with a password if single sign-on stops working. IT names them in the server configuration file, so ask IT to add one.',
            done: signIn.data.emergency_admin !== null,
            to: '/admin/settings/sign-in',
            action: 'See sign-in settings',
          },
        ]),
  ];
  return (
    <StepGuide
      title="Set up a class"
      lead={`${stepCounts[steps.length] ?? String(steps.length)} steps from an empty studio to a class that can start its labs.`}
      steps={steps}
    />
  );
}

interface TeachingGuideProps {
  libraryOpen: boolean;
  gradingOpen: boolean;
}

export function TeachingGuide({ libraryOpen, gradingOpen }: TeachingGuideProps) {
  const labs = useQuery(homeQueries.authoredLabs);
  const grading = useQuery({ ...homeQueries.gradingQueue, enabled: gradingOpen });
  const noBatch = useHasNoBatch();
  if (noBatch) {
    return <NoBatchState />;
  }
  if (labs.isError) {
    return null;
  }
  if (labs.data === undefined || (gradingOpen && grading.isPending)) {
    return <StepGuide title="Run a lab with your class" lead="" steps={null} />;
  }
  const authored = labs.data.labs;
  const published = authored.some((lab) => lab.assignments > 0 || lab.batches.length > 0);
  const draft = authored.find((lab) => !lab.latest_published) ?? authored.at(0);
  const steps: GuideStep[] = [
    {
      title: libraryOpen ? 'Pick a lab from the library' : 'Build a lab',
      detail: libraryOpen
        ? 'Start from a ready-made lab and make it your own, or build one from scratch.'
        : 'Write the lab notebook and its instructions.',
      done: authored.length > 0,
      to: libraryOpen ? '/teaching/library' : '/teaching/labs',
      action: libraryOpen ? 'Open the lab library' : 'Build a lab',
    },
    {
      title: 'Publish it to a batch',
      detail: 'Choose the batch, the due date and, if you like, a class time. Students see it straight away.',
      done: published,
      to: draft === undefined ? '/teaching/labs' : `/teaching/labs/${draft.id}`,
      action: 'Publish a lab',
    },
  ];
  if (gradingOpen) {
    steps.push({
      title: 'Grade and release',
      detail: 'Check the automatic scores, change any you disagree with, then release the grades.',
      done: (grading.data?.assignments ?? []).some((assignment) => assignment.released_at !== null),
      to: '/grading/review',
      action: 'Open grading',
    });
  }
  return <StepGuide title="Run a lab with your class" lead="From a ready-made lab to released grades." steps={steps} />;
}

export function StudentLabGuide({ gradingOpen }: { gradingOpen: boolean }) {
  const labs = useQuery(homeQueries.assignedLabs);
  const [now] = useState(Date.now);
  if (labs.isError) {
    return null;
  }
  if (labs.data === undefined) {
    return <StepGuide title="Do your next lab" lead="" steps={null} />;
  }
  const next = labs.data.labs
    .filter((lab) => lab.status === 'not_started')
    .sort((left, right) => new Date(left.due_at).getTime() - new Date(right.due_at).getTime())
    .at(0);
  if (next === undefined) {
    return null;
  }
  const late = urgencyOf(next.due_at, now) === 'late';
  const labPath = `/labs/${next.assignment_id}`;
  const steps: GuideStep[] = [
    {
      title: 'Open the lab',
      detail: 'Read the instructions. The notebook opens with everything already installed.',
      done: false,
      to: labPath,
      action: 'Open the lab',
    },
    {
      title: 'Run the notebook',
      detail: 'Run each cell from the top. Save as you go: the studio keeps every version.',
      done: false,
      to: labPath,
      action: 'Go to the notebook',
    },
    {
      title: 'Submit your work',
      detail: late
        ? `This lab was due ${when(next.due_at)}. Submit as soon as you can.`
        : `Hand it in before ${when(next.due_at)}.`,
      done: false,
      to: gradingOpen ? `/grading/assignments/${next.assignment_id}` : labPath,
      action: 'Submit your work',
    },
  ];
  return <StepGuide title={`Do your next lab: ${next.title}`} lead={`For ${next.batch_name}.`} steps={steps} />;
}
