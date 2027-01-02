import { useQuery } from '@tanstack/react-query';
import { ButtonLink } from '../ui/Button';
import { PageHead } from '../ui/PageHead';
import { menuRoleOf, type MenuRole } from './navMap';
import { adminContactQuery } from './useRights';
import { useWorkspace } from './workspace';

interface Answer {
  ask: string;
  say: string;
  to: string;
  open: string;
}

const messages: Answer = {
  ask: 'Where do I see news about my requests and grades?',
  say: 'The bell at the top shows how many messages you have not read.',
  to: '/messages',
  open: 'Open my messages',
};

const answers: Readonly<Record<MenuRole, readonly Answer[]>> = {
  student: [
    { ask: 'How do I start a lab?', say: 'Open the lab and run each cell from the top.', to: '/labs', open: 'Open my labs' },
    { ask: 'How do I get back to my work?', say: 'Every lab you started has its own notebook, with earlier versions you can restore.', to: '/notebooks', open: 'Open my notebooks' },
    { ask: 'How do I submit?', say: 'Press Submit next to the lab. Your mark shows once your instructor releases the grades.', to: '/grading', open: 'Open my grades' },
    { ask: 'How do I get more GPU time?', say: 'Send a request with a time and a reason.', to: '/planner/practice', open: 'Request GPU time' },
    messages,
  ],
  mentor: [
    { ask: 'How do I give my class a lab?', say: 'Open a lab, then publish it to a batch with a due date.', to: '/teaching/labs', open: 'Open my labs' },
    { ask: 'How do I add students?', say: 'Open your batch to see who is in it. Ask an administrator if you cannot add someone.', to: '/batches', open: 'Open my batches' },
    { ask: 'How do I plan classes for a term?', say: 'Choose a batch, a lab and a time, then repeat it for as many weeks as you need.', to: '/planner/booking', open: 'Book classes' },
    { ask: 'How do students get their marks?', say: 'Review the scores, then release them. Students see nothing before that.', to: '/grading/review', open: 'Open grading' },
    { ask: 'Where are attendance and results?', say: 'The weekly report has both, and can be downloaded.', to: '/reports/weekly', open: 'Open the report' },
    messages,
  ],
  admin: [
    { ask: 'How do I set up a class?', say: 'The steps are on the Overview page, and show what is still to do.', to: '/', open: 'Open the overview' },
    { ask: 'How do I add people or change a role?', say: 'Add a person, or open one to change what they can do.', to: '/admin/users', open: 'Open people' },
    { ask: 'A page is missing for someone. Why?', say: 'Their role may not include it, or the feature may be turned off.', to: '/admin/settings/features', open: 'Open features' },
    { ask: 'Who changed something?', say: 'Every change is in the audit log, with the person and the time.', to: '/admin/audit', open: 'Open the audit log' },
    { ask: 'Is everything connected?', say: 'Connections shows each service the studio depends on.', to: '/admin/settings/connections', open: 'Open connections' },
    messages,
  ],
  researcher: [
    { ask: 'How do I work on a GPU?', say: 'Book a time, then check in when it starts.', to: '/research', open: 'Book a GPU' },
    { ask: 'How do I run a long job?', say: 'Queue it. It starts when a GPU share is free, and needs no booking.', to: '/experiments', open: 'Open training jobs' },
    { ask: 'How do I train a model on my data?', say: 'Choose a model and a dataset, then follow the run.', to: '/finetune', open: 'Fine-tune a model' },
    { ask: 'Where do I keep my data?', say: 'Add a dataset once, then use it in any job.', to: '/datasets', open: 'Open datasets' },
    messages,
  ],
};

export function HelpPage() {
  const { person, paths } = useWorkspace();
  const contact = useQuery(adminContactQuery).data;
  const shown = answers[menuRoleOf(person.roles)].filter((answer) => paths.has(answer.to));
  return (
    <>
      <PageHead title="Help" subtitle="Short answers, and the page that does it." />
      <ul aria-label="Questions" className="flex flex-col divide-y divide-line/70 rounded-lg bg-bg shadow-cell">
        {shown.map((answer) => (
          <li key={answer.ask} className="flex flex-wrap items-center justify-between gap-x-8 gap-y-3 px-6 py-5">
            <div className="min-w-0 flex-1 basis-80">
              <h2 className="text-base font-medium text-ink">{answer.ask}</h2>
              <p className="mt-1 text-base text-muted">{answer.say}</p>
            </div>
            <ButtonLink to={answer.to}>{answer.open}</ButtonLink>
          </li>
        ))}
      </ul>
      <section className="rounded-lg bg-side p-6">
        <h2 className="text-md font-medium text-ink">Still stuck?</h2>
        <p className="mt-1 text-base text-muted">
          {typeof contact === 'string' && contact !== ''
            ? `Reach the AI Lab administrators: ${contact}`
            : 'Ask your faculty member or the AI Lab administrators.'}
        </p>
      </section>
    </>
  );
}
