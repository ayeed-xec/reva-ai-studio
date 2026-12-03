import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select } from '../../ui/Field';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { restoreAnswerLength, setAnswerLength, type LiveClass, type LiveStudent } from './api';
import { answerLengthLabel, answerLengthTokens, answerWords, progressLabels } from './labels';

const progressTones: Record<LiveStudent['progress'], PillTone> = {
  done: 'ok',
  working: 'info',
  stuck: 'err',
  not_signed_in: 'neutral',
};

function plural(count: number, one: string, many: string) {
  return `${String(count)} ${count === 1 ? one : many}`;
}

export function ClassFigures({ live }: { live: LiveClass }) {
  const signedIn = live.on_class_list - live.not_signed_in;
  return (
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi
          label="Students here now"
          value={`${String(live.here_now)} of ${String(live.on_class_list)}`}
          detail={
            live.not_signed_in === 0
              ? 'Everyone on the class list has signed in.'
              : `${plural(live.not_signed_in, 'student has', 'students have')} not signed in yet.`
          }
          progress={{ value: live.here_now, max: Math.max(live.on_class_list, 1) }}
        />
        <Kpi label="Done" value={String(live.done)} detail="Every lab is graded." />
        <Kpi label="Working" value={String(live.working)} detail="Still at it." />
        <Kpi
          label="Stuck"
          value={String(live.stuck)}
          detail={live.stuck === 0 ? 'Nobody needs you right now.' : 'A lab could not be graded or scored nothing.'}
        />
        <Kpi
          label="Waiting for the model"
          value={String(live.waiting_for_model)}
          detail="Questions in line right now, from every class."
        />
      </KpiRow>
      {signedIn === 0 ? null : (
        <p className="text-sm text-muted">
          {`Done, working and stuck count the ${plural(signedIn, 'student', 'students')} who have signed in.`}
        </p>
      )}
    </div>
  );
}

export function StudentsPanel({ live }: { live: LiveClass }) {
  return (
    <Panel title="Students in this class" flush>
      <div className="p-4">
        {live.students.length === 0 ? (
          <EmptyState
            title="No students on this class list yet"
            detail="The AI Lab administrators import the class list. Once they have, your students appear here."
            action={<ButtonLink to="/batches">Open my classes</ButtonLink>}
          />
        ) : (
          <Table
            caption="Students in this class"
            rows={live.students}
            rowKey={(student) => student.roll_number}
            columns={[
              {
                header: 'Student',
                cell: (student) => (
                  <>
                    <span className="font-semibold text-ink">{student.name}</span>
                    <span className="ml-2 text-muted">{student.roll_number}</span>
                  </>
                ),
              },
              {
                header: 'Here now',
                cell: (student) => <Pill tone={student.here ? 'ok' : 'neutral'}>{student.here ? 'Here' : 'Not here'}</Pill>,
              },
              {
                header: 'Progress',
                cell: (student) => (
                  <>
                    <Pill tone={progressTones[student.progress]}>{progressLabels[student.progress]}</Pill>
                    {student.labs === 0 || student.progress === 'not_signed_in' ? null : (
                      <span className="ml-2 text-muted">{`${String(student.graded_labs)} of ${String(student.labs)} labs graded`}</span>
                    )}
                  </>
                ),
              },
              {
                header: 'Questions to the model',
                numeric: true,
                cell: (student) => student.model_requests,
              },
            ]}
          />
        )}
      </div>
    </Panel>
  );
}

export function AnswerLengthPanel({ session, live }: { session: string; live: LiveClass }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const { usual_tokens: usual, class_tokens: raised, current_tokens: current } = live.answer_length;
  const [chosen, setChosen] = useState<number | null>(null);
  const selected = chosen ?? current;
  const choices = [...new Set([...answerLengthTokens, usual, current])].sort((left, right) => left - right);
  const refresh = () => queryClient.invalidateQueries({ queryKey: ['labs', 'live', session] });
  const save = useMutation({
    mutationFn: () => setAnswerLength(session, selected),
    onSuccess: async () => {
      show(`This class now gets answers of about ${String(answerWords(selected))} words.`, 'ok');
      setChosen(null);
      await refresh();
    },
  });
  const restore = useMutation({
    mutationFn: () => restoreAnswerLength(session),
    onSuccess: async () => {
      show('This class is back to the usual answer length.', 'ok');
      setChosen(null);
      await refresh();
    },
  });
  const failure = save.error ?? restore.error;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  return (
    <Panel title="Give this class more answer length">
      <form aria-label="Answer length for this class" onSubmit={submit} className="flex flex-col gap-3">
        <p className="text-sm text-muted">
          {raised === null
            ? `Students get ${answerLengthLabel(usual, usual).toLowerCase()} from the model. Pick a longer answer if students need more, or a shorter one to keep the model free for everyone.`
            : `This class gets about ${String(answerWords(raised))} words per answer instead of the usual ${String(answerWords(usual))}.`}{' '}
          It applies to every student in this class while the class session runs, except students you gave their own
          limits.
        </p>
        <div className="max-w-xs">
          <Field label="Answer length for this class">
            {(control) => (
              <Select
                {...control}
                value={String(selected)}
                onChange={(event) => {
                  setChosen(Number(event.target.value));
                }}
                options={choices.map((tokens) => ({ value: String(tokens), label: answerLengthLabel(tokens, usual) }))}
              />
            )}
          </Field>
        </div>
        {failure === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {failure.message}
          </p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={save.isPending || selected === current}>
            {save.isPending ? 'Saving the answer length' : 'Save answer length'}
          </Button>
          {raised === null ? null : (
            <Button
              disabled={restore.isPending}
              onClick={() => {
                restore.mutate();
              }}
            >
              Back to the usual length
            </Button>
          )}
        </div>
      </form>
    </Panel>
  );
}
