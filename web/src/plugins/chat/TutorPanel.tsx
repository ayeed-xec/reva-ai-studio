import { queryOptions, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { Panel } from '../../ui/Panel';
import { Segmented } from '../../ui/Segmented';
import { useToasts } from '../../ui/toasts';

type Strictness = components['schemas']['TutorStrictness'];

const choices: readonly { value: Strictness; label: string; detail: string }[] = [
  { value: 'relaxed', label: 'Relaxed', detail: 'Explains, works examples and may give final answers to practice questions.' },
  { value: 'standard', label: 'Standard', detail: 'Guides step by step and gives a hint before any answer.' },
  { value: 'strict', label: 'Strict', detail: 'Hints and questions only: never a final answer or complete code.' },
];

function tutoringQuery(batch: string) {
  return queryOptions({
    queryKey: ['chat', 'tutoring', batch],
    queryFn: () => answerOf(studioApi.GET('/api/chat/tutoring/batches/{batch}', { params: { path: { batch } } })),
    retry: false,
  });
}

export function TutorPanel({ batch, batchName }: { batch: string; batchName: string }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const tutoring = useQuery(tutoringQuery(batch));
  const save = useMutation({
    mutationFn: (strictness: Strictness) =>
      answerOf(studioApi.PUT('/api/chat/tutoring/batches/{batch}', { params: { path: { batch } }, body: { strictness } })),
    onSuccess: (saved) => {
      queryClient.setQueryData(tutoringQuery(batch).queryKey, saved);
      show(`The chat tutor for ${batchName} is now ${saved.strictness}.`, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  if (tutoring.data === undefined) {
    return null;
  }
  const current = choices.find((choice) => choice.value === tutoring.data.strictness);
  if (current === undefined) {
    return null;
  }
  return (
    <Panel title="Chat tutor">
      <div className="flex flex-col gap-2 p-4">
        <p className="text-sm text-muted">
          How much the chat tutor gives away to students of this batch. It never reveals lab solutions or hidden checks.
        </p>
        {tutoring.data.can_set ? (
          <Segmented
            label={`Chat tutor strictness for ${batchName}`}
            options={choices}
            value={current.value}
            onChange={(strictness) => {
              save.mutate(strictness);
            }}
          />
        ) : null}
        <p className="text-sm">
          <strong>{current.label}.</strong> {current.detail}
        </p>
      </div>
    </Panel>
  );
}
