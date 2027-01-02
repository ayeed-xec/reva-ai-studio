import { useQuery } from '@tanstack/react-query';
import { StudioApiError } from '../../../api/client';
import { Button, ButtonLink } from '../../../ui/Button';
import { formatDateTime } from '../../../ui/formatDate';
import { useToasts } from '../../../ui/toasts';
import { isSubmittable, labGradingQuery, useSubmitSavedNotebook, type MyAssignment } from '../api';
import { latestSubmission } from '../LabPanel';

const NOT_SENT = 'Your work was not sent. Check your connection, then submit again. Nothing is lost.';

function dueOf(page: MyAssignment) {
  const due = page.extension?.due_at ?? page.assignment.due_at;
  return { due, past: Date.parse(due) < Date.now() };
}

export function DueLine({ assignment }: { assignment: string }) {
  const grading = useQuery(labGradingQuery(assignment));
  if (grading.data === undefined) {
    return null;
  }
  const { due, past } = dueOf(grading.data);
  return (
    <span className={`text-sm ${past && latestSubmission(grading.data) === undefined ? 'font-medium text-warn' : 'text-muted'}`}>
      {`${past ? 'Was due' : 'Due'} ${formatDateTime(due)}`}
    </span>
  );
}

export function HandInState({ assignment, parts }: { assignment: string; parts: number }) {
  const grading = useQuery(labGradingQuery(assignment));
  if (grading.data === undefined) {
    return null;
  }
  const last = latestSubmission(grading.data);
  return last === undefined ? (
    <p className="text-muted">{`Submit at the end of part ${String(parts)}.`}</p>
  ) : (
    <div className="flex flex-col items-start gap-3">
      <p className="text-muted">{`Submitted ${formatDateTime(last.submitted_at)}${last.late ? ', late' : ''}.`}</p>
      <ButtonLink size="sm" to={`/grading/assignments/${assignment}`}>
        See my submission
      </ButtonLink>
    </div>
  );
}

interface SubmitProps {
  assignment: string;
  title: string;
  text: () => string;
  left: number;
}

export function Submit({ assignment, title, text, left }: SubmitProps) {
  const submit = useSubmitSavedNotebook(assignment);
  const grading = useQuery(labGradingQuery(assignment));
  const show = useToasts((state) => state.show);
  const last = grading.data === undefined ? undefined : latestSubmission(grading.data);
  const due = grading.data === undefined ? undefined : dueOf(grading.data);
  const send = () => {
    const parsed: unknown = JSON.parse(text());
    if (!isSubmittable(parsed)) {
      return;
    }
    submit.mutate(parsed, {
      onSuccess: () => {
        show(`Submitted ${title}. It is being graded now.`, 'ok');
      },
    });
  };
  return (
    <section aria-label="Submit your work" className="flex flex-col items-start gap-4 rounded-lg bg-bg p-7 shadow-cell">
      <h2 className="text-lg font-medium tracking-tight text-ink">Hand in your work</h2>
      <p className="max-w-prose text-base text-text">
        {left === 0
          ? 'Every step is done. Submit when you are happy with it.'
          : `${String(left)} ${left === 1 ? 'step is' : 'steps are'} still open. You can submit now and again later.`}
      </p>
      {due === undefined ? null : (
        <p className={`text-sm ${due.past ? 'text-warn' : 'text-muted'}`}>
          {due.past ? `This was due ${formatDateTime(due.due)}. You can still submit; it is marked late.` : `Due ${formatDateTime(due.due)}`}
        </p>
      )}
      <div className="flex flex-wrap items-center gap-3">
        <Button variant="primary" onClick={send} busy={submit.isPending}>
          {last === undefined ? 'Submit my work' : 'Submit again'}
        </Button>
        {last === undefined ? null : (
          <ButtonLink to={`/grading/assignments/${assignment}`}>
            {last.state === 'queued' ? 'Being graded. See my submission' : 'See my submission'}
          </ButtonLink>
        )}
      </div>
      {last === undefined ? null : (
        <p className="text-sm text-muted">{`Last submitted ${formatDateTime(last.submitted_at)}${last.late ? ', late' : ''}.`}</p>
      )}
      {submit.isError ? (
        <p role="alert" className="rounded-box bg-err-bg px-3 py-2 text-sm text-err">
          {submit.error instanceof StudioApiError ? submit.error.message : NOT_SENT}
        </p>
      ) : null}
    </section>
  );
}
