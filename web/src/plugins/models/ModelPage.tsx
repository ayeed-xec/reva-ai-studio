import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useNavigate, useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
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
  shareNow,
  size,
  startEngine,
  stopEngine,
  tooBig,
  tryModel,
  withdraw,
  type Booking,
  type ModelDetail,
  type ModelRequest,
  type RequestDraft,
} from './api';
import { ModelStatePill } from './ModelState';

function when(text: string) {
  return new Date(text).toLocaleString();
}

function useRefresh() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: modelsKey });
}

function Checks({ model }: { model: ModelDetail }) {
  if (model.checks.length === 0) {
    return null;
  }
  return (
    <Panel title="Checks">
      <ul className="flex flex-col gap-2 text-sm">
        {model.checks.map((check) => (
          <li key={check.label} className="flex items-start gap-2">
            <Pill tone={check.ok ? 'ok' : 'err'}>{check.ok ? 'Passed' : 'Failed'}</Pill>
            <span>
              <span className="font-medium text-ink">{check.label}. </span>
              <span className="text-muted">{check.detail}</span>
            </span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

function ResumeUpload({ model }: { model: ModelDetail }) {
  const [files, setFiles] = useState<File[]>([]);
  const refresh = useRefresh();
  const show = useToasts((state) => state.show);
  const send = useMutation({
    mutationFn: () => sendFiles(model.id, chosenFiles(files), () => undefined),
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
      <div className="flex flex-col gap-2 text-sm">
        <p className="text-muted">
          {`${String(missing.length)} files are not complete. Choose the same files again; the upload carries on where each one stopped.`}
        </p>
        <input
          type="file"
          multiple
          aria-label="Model files"
          className="text-sm"
          onChange={(event) => {
            setFiles(Array.from(event.target.files ?? []));
          }}
        />
        <div>
          <Button
            variant="primary"
            disabled={send.isPending || files.length === 0}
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
    onError: (error) => {
      setAnswer(error.message);
    },
  });
  return (
    <form
      aria-label="Try the model"
      className="flex flex-col gap-2"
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
      {answer === '' ? null : (
        <p aria-live="polite" className="whitespace-pre-wrap rounded-box border border-line bg-side p-3 text-sm">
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
      <p>
        <span className="font-medium text-ink">Address: </span>
        <span className="font-mono">{`${address}/api/gateway/v1`}</span>
        <span className="font-medium text-ink"> Model: </span>
        <span className="font-mono">{model.served_name}</span>
      </p>
      <details>
        <summary className="cursor-pointer text-action">Use it from a notebook</summary>
        <pre className="mt-2 overflow-x-auto rounded-box border border-line bg-side p-3 font-mono text-xs">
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
          <Button
            disabled={change.isPending}
            onClick={() => {
              change.mutate();
            }}
          >
            Stop
          </Button>
        }
      >
        <div className="flex flex-col gap-4">
          <p className="text-sm text-muted">
            {engine.state === 'running'
              ? `Running on ${engine.slice} until ${when(engine.ends_at)}, when your booking ends.`
              : `Starting on ${engine.slice}. The model loads onto the GPU; this can take a few minutes.`}
          </p>
          {engine.state === 'running' ? <Playground model={model} /> : null}
          <Reach model={model} />
        </div>
      </Panel>
    );
  }
  return (
    <Panel title="Test it privately">
      {bookings.length === 0 ? (
        <p className="text-sm text-muted">
          You can run it during one of your GPU bookings. Book a share under Research, then come back while it runs.
        </p>
      ) : (
        <form
          aria-label="Start the model"
          className="flex flex-col gap-3"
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
                  label: `${each.slice} (${String(each.memory_gib)} GB) until ${when(each.ends_at)}`,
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

const serveSteps = ['Add the model', 'Copy it to the tier', 'Serve it on the tier', 'People can use it'];

function serveStep(state: ModelRequest['state']) {
  if (state === 'published') {
    return 3;
  }
  return state === 'approved' ? 2 : 1;
}

function ServeSteps({ request }: { request: ModelRequest }) {
  const at = serveStep(request.state);
  return (
    <ol aria-label="Steps to serve the model" className="flex flex-wrap gap-3 text-sm">
      {serveSteps.map((step, index) => (
        <li key={step} aria-current={index === at ? 'step' : undefined} className={index === at ? 'font-medium text-ink' : 'text-muted'}>
          {`${String(index + 1)}. ${step}${index < at ? ' (done)' : ''}`}
        </li>
      ))}
    </ol>
  );
}

function SharedState({ model, request }: { model: ModelDetail; request: ModelRequest }) {
  const rights = useRights();
  const link = servingLink(request);
  return (
    <>
      {rights.everywhere('models.review') ? <ServeSteps request={request} /> : null}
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
  const reviewer = useRights().everywhere('models.review');
  const open = model.request !== null && ['waiting', 'copying', 'approved', 'published'].includes(model.request.state);
  const request = model.request;
  const change = useMutation({
    mutationFn: async () => {
      if (open && request !== null) {
        await withdraw(request.id);
      } else if (reviewer) {
        await shareNow(model.id, card);
      } else {
        await askToShare(model.id, card);
      }
    },
    onSuccess: async () => {
      let done = 'Your request was sent to the administrators.';
      if (open) {
        done = 'The request was withdrawn.';
      } else if (reviewer) {
        done = 'Copying the model to the tier. The next step appears here when it is done.';
      }
      show(done, 'ok');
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
    <Panel title={reviewer ? 'Serve it for people' : 'Ask to share it'}>
      <form
        aria-label={reviewer ? 'Serve the model' : 'Ask to share the model'}
        className="grid gap-3 md:grid-cols-2"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          change.mutate();
        }}
      >
        <p className="text-sm text-muted md:col-span-2">
          {request === null
            ? reviewer
              ? 'You decide this yourself: the files are copied to the tier at once, then you start serving it in the cluster console. The card is kept with the model for the record.'
              : 'Nobody else can see or call this model until an administrator approves. They read this card to decide.'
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
                { value: 'researchers', label: reviewer ? 'Researchers (researcher tier)' : 'Researchers' },
                ...(studentPublishing
                  ? [{ value: 'everyone', label: reviewer ? 'Researchers and students (student tier)' : 'Researchers and students' }]
                  : []),
              ]}
              onChange={(event) => {
                setCard({ ...card, audience: event.target.value === 'everyone' ? 'everyone' : 'researchers' });
              }}
            />
          )}
        </Field>
        <div className="flex items-end">
          <Button type="submit" variant="primary" disabled={change.isPending}>
            {reviewer ? 'Copy it to the tier' : 'Send the request'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}

function History({ model }: { model: ModelDetail }) {
  return (
    <Panel title="History">
      <ul className="flex flex-col gap-1 text-sm">
        {model.events.map((event, index) => (
          <li key={`${event.at}-${String(index)}`}>
            <span className="text-muted">{when(event.at)} </span>
            {event.detail}
          </li>
        ))}
      </ul>
    </Panel>
  );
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
        subtitle={`${model.repository ?? 'Uploaded from a computer'} · ${size(model.bytes)} · call it as ${model.served_name}`}
        actions={
          <Button
            disabled={remove.isPending}
            onClick={() => {
              if (window.confirm(`Delete ${model.name} and its files?`)) {
                remove.mutate();
              }
            }}
          >
            Delete
          </Button>
        }
      />
      <div className="flex flex-col gap-4">
        <div className="flex flex-wrap items-center gap-2 text-sm">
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
        <Checks model={model} />
        <History model={model} />
      </div>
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
