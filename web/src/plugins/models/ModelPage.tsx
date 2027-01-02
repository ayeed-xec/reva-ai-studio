import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useNavigate, useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useWorkspace } from '../../shell/workspace';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { Meter } from '../../ui/Meter';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { SplitLayout } from '../../ui/SplitLayout';
import { useToasts } from '../../ui/toasts';
import {
  askToShare,
  chosenFiles,
  deleteModel,
  modelQuery,
  modelsKey,
  modelsQuery,
  notebookExample,
  requestLabels,
  retryDownload,
  sendFiles,
  servingLink,
  size,
  startEngine,
  stopEngine,
  tooBig,
  tryModel,
  withdraw,
  type Booking,
  type ModelDetail,
  type ModelRequest,
  type Progress,
  type RequestDraft,
} from './api';
import { Facts } from './Facts';
import { fileInput } from './fileInput';
import { ModelStatePill } from './ModelState';
import { formatDateTime } from '../../ui/formatDate';

function useRefresh() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: modelsKey });
}

function Checks({ model }: { model: ModelDetail }) {
  if (model.checks.length === 0) {
    return null;
  }
  return (
    <section aria-label="Checks" className="flex flex-col gap-3">
      <h2 className="text-base font-medium text-ink">Checks</h2>
      <ul className="flex flex-col gap-3 text-sm">
        {model.checks.map((check) => (
          <li key={check.label} className="flex flex-col gap-0.5">
            <span className="flex items-center justify-between gap-3 font-medium text-ink">
              {check.label}
              <Pill tone={check.ok ? 'ok' : 'err'}>{check.ok ? 'Passed' : 'Failed'}</Pill>
            </span>
            <span className="text-muted">{check.detail}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

function ResumeUpload({ model }: { model: ModelDetail }) {
  const [files, setFiles] = useState<File[]>([]);
  const [progress, setProgress] = useState<Progress | null>(null);
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const send = useMutation({
    mutationFn: () => sendFiles(model.id, chosenFiles(files), setProgress),
    onSuccess: async () => {
      show('The files are in and were checked.', 'ok');
      await refresh();
    },
    onError: async (error) => {
      show(error.message, 'err');
      await refresh();
    },
  });
  const missing = model.files.filter((file) => file.received < file.bytes);
  return (
    <Panel title="Finish the upload">
      <div className="flex flex-col gap-4 text-sm">
        <p className="text-muted">
          {`${missing.length === 1 ? '1 file is' : `${String(missing.length)} files are`} not complete. Choose the same files again; the upload carries on where each one stopped.`}
        </p>
        <input
          type="file"
          multiple
          aria-label="Model files"
          className={fileInput}
          onChange={(event) => {
            setFiles(Array.from(event.target.files ?? []));
          }}
        />
        {progress === null || !send.isPending ? null : (
          <div className="flex items-center gap-2 text-muted">
            <Meter label="Upload progress" value={progress.sent} max={Math.max(progress.total, 1)} />
            {`${size(progress.sent)} of ${size(progress.total)} sent`}
          </div>
        )}
        <div>
          <Button
            variant="primary"
            busy={send.isPending}
            disabled={files.length === 0}
            onClick={() => {
              send.mutate();
            }}
          >
            Carry on uploading
          </Button>
        </div>
      </div>
    </Panel>
  );
}

function Playground({ model }: { model: ModelDetail }) {
  const [prompt, setPrompt] = useState('');
  const [answer, setAnswer] = useState('');
  const ask = useMutation({
    mutationFn: () => tryModel(model.served_name, prompt),
    onSuccess: setAnswer,
  });
  return (
    <form
      aria-label="Try the model"
      className="flex flex-col gap-4"
      onSubmit={(event: FormEvent<HTMLFormElement>) => {
        event.preventDefault();
        ask.mutate();
      }}
    >
      <Field label="Ask your model">
        {(control) => (
          <TextArea
            {...control}
            rows={3}
            value={prompt}
            onChange={(event) => {
              setPrompt(event.target.value);
            }}
          />
        )}
      </Field>
      <div>
        <Button type="submit" variant="primary" disabled={ask.isPending || prompt.trim() === ''}>
          {ask.isPending ? 'Waiting for the answer' : 'Send'}
        </Button>
      </div>
      {ask.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {ask.error.message}
        </p>
      )}
      {answer === '' || ask.error !== null ? null : (
        <p aria-live="polite" className="whitespace-pre-wrap rounded-lg bg-side p-4 text-sm">
          {answer}
        </p>
      )}
    </form>
  );
}

function Reach({ model }: { model: ModelDetail }) {
  const address = window.location.origin;
  return (
    <div className="flex flex-col gap-2 text-sm">
      <p className="text-muted">
        Only you can call it, with your signed-in session or one of your access keys, until the booking ends.
      </p>
      <p className="flex flex-col gap-1">
        <span className="text-muted">Address</span>
        <span className="font-mono break-all">{`${address}/api/gateway/v1`}</span>
      </p>
      <details>
        <summary className="cursor-pointer text-action">Use it from a notebook</summary>
        <pre className="mt-2 overflow-x-auto rounded-lg bg-side p-4 font-mono text-xs">
          {notebookExample(address, model.served_name)}
        </pre>
      </details>
    </div>
  );
}

function TestPanel({ model, bookings }: { model: ModelDetail; bookings: readonly Booking[] }) {
  const [picked, setBooking] = useState('');
  const booking = bookings.some((each) => each.id === picked) ? picked : (bookings[0]?.id ?? '');
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const engine = model.engine;
  const { paths } = useWorkspace();
  const change = useMutation({
    mutationFn: async () => {
      await (engine === null ? startEngine(model.id, booking) : stopEngine(engine.id));
    },
    onSuccess: async () => {
      show(engine === null ? 'The model is starting. Loading can take a few minutes.' : 'The model was stopped.', 'ok');
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  if (model.state !== 'ready') {
    return null;
  }
  if (engine !== null) {
    return (
      <Panel
        title="Test it privately"
        actions={
          <ConfirmButton
            disabled={change.isPending}
            title={`Stop ${model.name}?`}
            detail="It stops answering now. You can start it again while your booking runs, and loading takes a few minutes."
            confirm="Stop the model"
            danger
            onConfirm={() => {
              change.mutate();
            }}
          >
            Stop
          </ConfirmButton>
        }
      >
        <div className="flex flex-col gap-4">
          <p className="text-sm text-muted">
            {engine.state === 'running'
              ? `Running on ${engine.slice} until ${formatDateTime(engine.ends_at)}, when your booking ends.`
              : `Starting on ${engine.slice}. The model loads onto the GPU; this can take a few minutes.`}
          </p>
          {engine.problem === null ? null : <p className="text-sm text-err">{engine.problem}</p>}
          {engine.state === 'running' ? <Playground model={model} /> : null}
          <Reach model={model} />
        </div>
      </Panel>
    );
  }
  return (
    <Panel title="Test it privately">
      {bookings.length === 0 ? (
        <div className="flex flex-col items-start gap-4">
          <p className="text-sm text-muted">
            You can run it during one of your GPU bookings. Book a GPU, check in when it starts, then come back here.
          </p>
          {paths.has('/research') ? (
            <ButtonLink to="/research" variant="primary">
              Book a GPU
            </ButtonLink>
          ) : null}
        </div>
      ) : (
        <form
          aria-label="Start the model"
          className="flex flex-col gap-5"
          onSubmit={(event: FormEvent<HTMLFormElement>) => {
            event.preventDefault();
            change.mutate();
          }}
        >
          <Field
            label="Booking"
            hint={`It needs about ${String(model.gpu_gib ?? 0)} GB of GPU memory. Starting it closes the notebook session of that booking.`}
          >
            {(control) => (
              <Select
                {...control}
                value={booking}
                options={bookings.map((each) => ({
                  value: each.id,
                  label: `GPU share ${each.slice} (${String(each.memory_gib)} GB) until ${formatDateTime(each.ends_at)}`,
                }))}
                onChange={(event) => {
                  setBooking(event.target.value);
                }}
              />
            )}
          </Field>
          <div>
            <Button type="submit" variant="primary" disabled={change.isPending || booking === ''}>
              Start on my booking
            </Button>
          </div>
        </form>
      )}
    </Panel>
  );
}

const emptyCard = (name: string): RequestDraft => ({
  name,
  source: '',
  licence: '',
  audience: 'researchers',
  reason: '',
});

function CardField({
  label,
  hint,
  value,
  long = false,
  onChange,
}: {
  label: string;
  hint: string;
  value: string;
  long?: boolean;
  onChange: (value: string) => void;
}) {
  return (
    <Field label={label} hint={hint}>
      {(control) =>
        long ? (
          <TextArea
            {...control}
            required
            rows={3}
            value={value}
            onChange={(event) => {
              onChange(event.target.value);
            }}
          />
        ) : (
          <TextInput
            {...control}
            required
            value={value}
            onChange={(event) => {
              onChange(event.target.value);
            }}
          />
        )
      }
    </Field>
  );
}

function SharedState({ model, request }: { model: ModelDetail; request: ModelRequest }) {
  const rights = useRights();
  const link = servingLink(request);
  return (
    <>
      {tooBig(model.gpu_gib, request.tier_gpu_gib) ? (
        <p role="alert" className="text-err">
          {`It needs about ${String(model.gpu_gib)} GB of GPU memory, but an engine on the ${request.tier} tier has ${String(request.tier_gpu_gib)} GB. It will probably not start there.`}
        </p>
      ) : null}
      {request.state === 'approved' && link !== null && rights.everywhere('clusterops.write') ? (
        <div>
          <ButtonLink variant="primary" to={link}>
            {`Serve it on the ${request.tier} tier`}
          </ButtonLink>
        </div>
      ) : null}
    </>
  );
}

function SharePanel({ model, studentPublishing }: { model: ModelDetail; studentPublishing: boolean }) {
  const [card, setCard] = useState<RequestDraft>(emptyCard(model.name));
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const open = model.request !== null && ['waiting', 'copying', 'approved', 'published'].includes(model.request.state);
  const request = model.request;
  const change = useMutation({
    mutationFn: async () => {
      await (open && request !== null ? withdraw(request.id) : askToShare(model.id, card));
    },
    onSuccess: async () => {
      show(open ? 'The request was withdrawn.' : 'Your request was sent to the administrators.', 'ok');
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  if (model.state !== 'ready') {
    return null;
  }
  if (open && request !== null) {
    return (
      <Panel title="Sharing">
        <div className="flex flex-col gap-2 text-sm">
          <p>
            <span className="font-medium text-ink">{requestLabels[request.state]}. </span>
            <span className="text-muted">{`Shared as ${request.served_name} with ${request.audience === 'everyone' ? 'researchers and students' : 'researchers'}.`}</span>
          </p>
          {request.problem === null ? null : <p className="text-err">{request.problem}</p>}
          <SharedState model={model} request={request} />
          {request.state === 'waiting' ? (
            <div>
              <Button
                disabled={change.isPending}
                onClick={() => {
                  change.mutate();
                }}
              >
                Withdraw the request
              </Button>
            </div>
          ) : null}
        </div>
      </Panel>
    );
  }
  return (
    <Panel title="Ask to share it">
      <form
        aria-label="Ask to share the model"
        className="grid items-start gap-x-5 gap-y-6 sm:grid-cols-2"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          change.mutate();
        }}
      >
        <p className="text-sm text-muted sm:col-span-2">
          {request === null
            ? 'Nobody else can see or call this model until an administrator approves. They read this card to decide.'
            : `Your last request was ${requestLabels[request.state].toLowerCase()}${request.note === null ? '.' : `: ${request.note}`}`}
        </p>
        <CardField
          label="Shared name"
          hint="The name people pick it by, such as qwen-tutor."
          value={card.name}
          onChange={(name) => {
            setCard({ ...card, name });
          }}
        />
        <CardField
          label="Licence"
          hint="As on the model's page, such as Apache-2.0."
          value={card.licence}
          onChange={(licence) => {
            setCard({ ...card, licence });
          }}
        />
        <CardField
          label="Source"
          hint="Where it comes from and how it was trained."
          long
          value={card.source}
          onChange={(source) => {
            setCard({ ...card, source });
          }}
        />
        <CardField
          label="Why others need it"
          hint="Who will use it and for what."
          long
          value={card.reason}
          onChange={(reason) => {
            setCard({ ...card, reason });
          }}
        />
        <Field label="Who may use it">
          {(control) => (
            <Select
              {...control}
              value={card.audience}
              options={[
                { value: 'researchers', label: 'Researchers' },
                ...(studentPublishing ? [{ value: 'everyone', label: 'Researchers and students' }] : []),
              ]}
              onChange={(event) => {
                setCard({ ...card, audience: event.target.value === 'everyone' ? 'everyone' : 'researchers' });
              }}
            />
          )}
        </Field>
        <div className="flex justify-end sm:col-span-2">
          <Button type="submit" disabled={change.isPending}>
            Send the request
          </Button>
        </div>
      </form>
    </Panel>
  );
}

function History({ model }: { model: ModelDetail }) {
  return (
    <details className="text-sm">
      <summary className="cursor-pointer font-medium text-ink">History</summary>
      <ul className="mt-3 flex flex-col gap-3">
        {model.events.map((event, index) => (
          <li key={`${event.at}-${String(index)}`} className="flex flex-col gap-0.5">
            <span>{event.detail}</span>
            <span className="text-xs text-muted">{formatDateTime(event.at)}</span>
          </li>
        ))}
      </ul>
    </details>
  );
}

function factsOf(model: ModelDetail) {
  return [
    { label: 'Call it as', value: model.served_name },
    { label: 'Size', value: size(model.bytes) },
    ...(model.gpu_gib === null ? [] : [{ label: 'GPU memory', value: `About ${String(model.gpu_gib)} GB` }]),
    { label: 'Who can use it', value: model.request === null ? 'Only you' : requestLabels[model.request.state] },
  ];
}

function Detail({ model }: { model: ModelDetail }) {
  const list = useQuery(modelsQuery);
  const navigate = useNavigate();
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const remove = useMutation({
    mutationFn: () => deleteModel(model.id),
    onSuccess: async () => {
      show(`${model.name} was deleted.`, 'ok');
      await refresh();
      await navigate('/my-models');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const retry = useMutation({
    mutationFn: () => retryDownload(model.id),
    onSuccess: refresh,
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <>
      <PageHead
        title={model.name}
        subtitle={model.repository ?? 'Uploaded from a computer'}
        actions={
          <ConfirmButton
            danger
            disabled={remove.isPending}
            title={`Delete ${model.name}?`}
            detail="Its files are deleted too. This cannot be undone."
            confirm="Delete"
            onConfirm={() => {
              remove.mutate();
            }}
          >
            Delete
          </ConfirmButton>
        }
      />
      <SplitLayout
        aside={
          <>
            <h2 className="text-md font-medium tracking-tight text-ink">About this model</h2>
            <Facts facts={factsOf(model)} />
            <Checks model={model} />
            <History model={model} />
          </>
        }
      >
        <div className="flex flex-wrap items-center gap-3 text-sm">
          <ModelStatePill model={model} />
          {model.problem === null ? null : <span className="text-err">{model.problem}</span>}
          {model.source === 'hugging_face' && model.state === 'failed' ? (
            <Button
              disabled={retry.isPending}
              onClick={() => {
                retry.mutate();
              }}
            >
              Try the download again
            </Button>
          ) : null}
        </div>
        {model.state === 'uploading' ? <ResumeUpload model={model} /> : null}
        <TestPanel model={model} bookings={list.data?.bookings ?? []} />
        <SharePanel model={model} studentPublishing={list.data?.student_publishing ?? false} />
      </SplitLayout>
    </>
  );
}

export default function ModelPage() {
  const { id = '' } = useParams();
  const model = useQuery(modelQuery(id));
  return (
    <QueryStatus query={model} loading="Loading the model" failure="The model could not be loaded">
      {(found) => <Detail model={found} />}
    </QueryStatus>
  );
}
