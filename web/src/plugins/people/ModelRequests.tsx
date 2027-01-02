import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button, ButtonLink } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { Field, TextArea } from '../../ui/Field';
import { Pill } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import { modelStateText, needsAdmin } from './modelStates';
import { RequestCard, RequestList, RequestSection } from './RequestSection';
import {
  approveModel,
  declineModel,
  modelRequestsKey,
  modelRequestsQuery,
  servingLink,
  unpublishModel,
  type ModelReview,
} from './api';

const GIB = 1024 ** 3;

interface Closing {
  request: ModelReview;
  kind: 'decline' | 'unpublish';
}

function NoteDialog({ closing, onClose }: { closing: Closing; onClose: () => void }) {
  const [note, setNote] = useState('');
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const { request, kind } = closing;
  const close = useMutation({
    mutationFn: () => (kind === 'decline' ? declineModel(request.id, note) : unpublishModel(request.id, note)),
    onSuccess: async () => {
      show(kind === 'decline' ? `Declined ${request.person}'s model.` : `${request.served_name} is no longer shared.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: modelRequestsKey });
      onClose();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Dialog title={kind === 'decline' ? `Decline ${request.name}?` : `Stop sharing ${request.served_name}?`} onClose={onClose}>
      <form
        className="flex flex-col gap-3"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          close.mutate();
        }}
      >
        <p className="text-sm text-muted">
          {kind === 'decline'
            ? `${request.person} reads this note with the decision.`
            : `Nobody can call it from now on. Remove its engine in the cluster console to free the GPU. ${request.person} reads this note.`}
        </p>
        <Field label="Note">
          {(control) => (
            <TextArea
              {...control}
              required
              rows={3}
              value={note}
              onChange={(event) => {
                setNote(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={close.isPending || note.trim() === ''}>
            {kind === 'decline' ? 'Decline' : 'Stop sharing'}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function Facts({ request }: { request: ModelReview }) {
  const facts = [
    ['From', `${request.repository ?? 'Uploaded'}, ${(request.bytes / GIB).toFixed(1)} GB`],
    ['GPU memory', `About ${String(request.gpu_gib ?? 0)} GB`],
    ['Source', request.source],
    ['Licence', request.licence],
  ] as const;
  const tooBig = request.gpu_gib !== null && request.tier_gpu_gib !== null && request.gpu_gib > request.tier_gpu_gib;
  return (
    <div className="flex flex-col gap-3 text-sm">
      <dl className="grid gap-x-8 gap-y-3 sm:grid-cols-2 xl:grid-cols-4">
        {facts.map(([name, value]) => (
          <div key={name} className="min-w-0">
            <dt className="text-muted">{name}</dt>
            <dd className="break-words text-ink">{value}</dd>
          </div>
        ))}
      </dl>
      {request.embedding ? <p>Embedding model: it turns text into vectors for search, not chat.</p> : null}
      {tooBig ? (
        <p className="text-err">{`Too big for the ${request.tier} tier: an engine there has ${String(request.tier_gpu_gib)} GB of GPU memory.`}</p>
      ) : null}
      {request.problem === null ? null : <p className="text-err">{request.problem}</p>}
    </div>
  );
}

function Actions({
  request,
  first,
  approving,
  onApprove,
  onClose,
}: {
  request: ModelReview;
  first: boolean;
  approving: boolean;
  onApprove: () => void;
  onClose: (kind: Closing['kind']) => void;
}) {
  const link = servingLink(request);
  const next = first ? 'primary' : 'secondary';
  return (
    <>
      {request.state === 'waiting' ? (
        <>
          <Button
            aria-label={`Decline ${request.name}`}
            onClick={() => {
              onClose('decline');
            }}
          >
            Decline
          </Button>
          <Button variant={next} disabled={approving} aria-label={`Approve ${request.name}`} onClick={onApprove}>
            Approve
          </Button>
        </>
      ) : null}
      {request.state === 'approved' || request.state === 'published' ? (
        <Button
          aria-label={`Stop sharing ${request.name}`}
          onClick={() => {
            onClose('unpublish');
          }}
        >
          Stop sharing
        </Button>
      ) : null}
      {request.state === 'approved' && link !== null ? (
        <ButtonLink variant={next} to={link}>
          Turn it on in the cluster console
        </ButtonLink>
      ) : null}
    </>
  );
}

export function ModelRequests() {
  const requests = useQuery(modelRequestsQuery);
  const [closing, setClosing] = useState<Closing | null>(null);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const approve = useMutation({
    mutationFn: (request: ModelReview) => approveModel(request.id),
    onSuccess: async (_, request) => {
      show(`Copying ${request.name} to the shared models folder.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: modelRequestsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  return (
    <>
      <RequestSection
        id="model-requests"
        title="Researchers' own models"
        query={requests}
        waiting={requests.data?.filter(needsAdmin).length}
        lead="Approving copies the model to the shared models folder. You then turn it on in the cluster console."
      >
        {(list) => {
          const next = list.find(needsAdmin);
          return (
            <RequestList label="Requests to share researchers' own models">
              {list.map((request) => (
                <RequestCard
                  key={request.id}
                  person={request.name}
                  about={`From ${request.person}, served as ${request.served_name}`}
                  status={<Pill tone={needsAdmin(request) ? 'warn' : 'neutral'}>{modelStateText[request.state]}</Pill>}
                  ask={request.audience === 'everyone' ? 'For researchers and students' : 'For researchers'}
                  reason={request.reason}
                  actions={
                    <Actions
                      request={request}
                      first={request === next}
                      approving={approve.isPending}
                      onApprove={() => {
                        approve.mutate(request);
                      }}
                      onClose={(kind) => {
                        setClosing({ request, kind });
                      }}
                    />
                  }
                >
                  <Facts request={request} />
                </RequestCard>
              ))}
            </RequestList>
          );
        }}
      </RequestSection>
      {closing === null ? null : (
        <NoteDialog
          closing={closing}
          onClose={() => {
            setClosing(null);
          }}
        />
      )}
    </>
  );
}
