import { queryOptions, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { answerOf, studioApi } from '../api/client';
import { Button, ButtonLink } from '../ui/Button';
import { Dialog } from '../ui/Dialog';
import { Field, TextArea } from '../ui/Field';
import { EmptyState } from '../ui/states';
import { useToasts } from '../ui/toasts';
import { useRights } from './useRights';
import { useWorkspace } from './workspace';

export const myBatchRequestQuery = queryOptions({
  queryKey: ['people', 'batch-requests', 'mine'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/batch-requests/mine'))).request,
});

export const taughtBatchCountQuery = queryOptions({
  queryKey: ['people', 'teaching', 'cohorts', 'count'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/teaching/cohorts'))).cohorts.length,
});

export function useHasNoBatch(enabled = true): boolean {
  const teaches = useRights().everywhere('people.view_own_cohorts');
  const count = useQuery({ ...taughtBatchCountQuery, enabled: enabled && teaches });
  return count.data === 0;
}

function AskDialog({ name, onClose }: { name: string; onClose: () => void }) {
  const [note, setNote] = useState(
    `Please add me, ${name}, as a teacher of the batch I teach this term. Batch name and year: `,
  );
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const send = useMutation({
    mutationFn: () => answerOf(studioApi.POST('/api/people/batch-requests', { body: { note } })),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: myBatchRequestQuery.queryKey });
      show('Your request is with the AI Lab administrators. They add you to your batch.', 'ok');
      onClose();
    },
  });
  return (
    <Dialog title="Ask the AI Lab to add you" onClose={onClose}>
      <Field
        label="Message to the AI Lab administrators"
        hint="Name the batch and year you teach, so they can add you to it."
        error={send.isError ? send.error.message : undefined}
      >
        {(control) => (
          <TextArea
            {...control}
            maxLength={500}
            rows={4}
            value={note}
            onChange={(event) => {
              setNote(event.target.value);
            }}
          />
        )}
      </Field>
      <div className="flex justify-end gap-2">
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="primary"
          disabled={send.isPending}
          onClick={() => {
            send.mutate();
          }}
        >
          {send.isPending ? 'Sending' : 'Send the request'}
        </Button>
      </div>
    </Dialog>
  );
}

export function NoBatchState() {
  const { person } = useWorkspace();
  const admin = person.roles.includes('Admin');
  const request = useQuery({ ...myBatchRequestQuery, enabled: !admin });
  const [asking, setAsking] = useState(false);
  if (admin) {
    return (
      <EmptyState
        title="There is no batch yet"
        detail="A batch is one class of students. Create a batch next, then import its students and choose who teaches it."
        action={
          <ButtonLink to="/admin/batches" variant="primary">
            Create a batch
          </ButtonLink>
        }
      />
    );
  }
  const waiting = request.data !== undefined && request.data !== null;
  return (
    <>
      <EmptyState
        title="You are not in a batch yet"
        detail={
          waiting
            ? 'You asked the AI Lab administrators to add you to your batch. Your batch appears here once they do.'
            : 'The AI Lab administrators add teachers to batches. Once you are in a batch, you can publish labs to it and grade its work.'
        }
        action={
          waiting ? undefined : (
            <Button
              variant="primary"
              onClick={() => {
                setAsking(true);
              }}
            >
              Ask the AI Lab to add you
            </Button>
          )
        }
      />
      {asking ? (
        <AskDialog
          name={person.display_name}
          onClose={() => {
            setAsking(false);
          }}
        />
      ) : null}
    </>
  );
}

export const myBatchQuery = queryOptions({
  queryKey: ['people', 'me', 'batch'],
  queryFn: () => answerOf(studioApi.GET('/api/people/me/batch')),
  retry: false,
});

export function StudentNoBatch() {
  const batch = useQuery(myBatchQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [note, setNote] = useState('Please add me to my batch. My batch and year: ');
  const send = useMutation({
    mutationFn: () => answerOf(studioApi.POST('/api/people/me/batch', { body: { note } })),
    onSuccess: (data) => {
      queryClient.setQueryData(myBatchQuery.queryKey, data);
      show('Your request is with the AI Lab administrators. They add you to your batch.', 'ok');
    },
  });
  if (batch.data === undefined || batch.data.in_batch) {
    return null;
  }
  if (batch.data.request !== null) {
    return (
      <EmptyState
        title="You are not in a batch yet"
        detail="You asked to be added to your batch. Your labs appear here once the AI Lab administrators add you."
      />
    );
  }
  return (
    <section aria-label="Not in a batch" className="flex flex-col gap-3 rounded-box border border-line bg-bg p-4">
      <EmptyState
        title="You are not in a batch yet"
        detail="Labs, GPU turns and grades come from your batch. Ask to be added and the AI Lab administrators will add you."
      />
      <Field label="Message to the AI Lab administrators" error={send.isError ? send.error.message : undefined}>
        {(control) => (
          <TextArea
            {...control}
            maxLength={500}
            rows={3}
            value={note}
            onChange={(event) => {
              setNote(event.target.value);
            }}
          />
        )}
      </Field>
      <div>
        <Button
          variant="primary"
          disabled={send.isPending}
          onClick={() => {
            send.mutate();
          }}
        >
          {send.isPending ? 'Sending' : 'Ask to be added'}
        </Button>
      </div>
    </section>
  );
}
