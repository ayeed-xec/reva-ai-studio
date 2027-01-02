import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId, useRef, useState, type FormEvent } from 'react';
import { Link, useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
import { Meter } from '../../ui/Meter';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Segmented } from '../../ui/Segmented';
import { SplitLayout } from '../../ui/SplitLayout';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import {
  addFromHub,
  addUpload,
  chosenFiles,
  forgetToken,
  modelsKey,
  modelsQuery,
  requestLabels,
  saveToken,
  size,
  type ModelList,
  type ModelSummary,
  type Progress,
} from './api';
import { fileInput } from './fileInput';
import { ModelStatePill } from './ModelState';

type Source = 'hub' | 'upload';

function TokenPanel({ saved }: { saved: boolean }) {
  const [token, setToken] = useState('');
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const change = useMutation({
    mutationFn: (next: string | null) => (next === null ? forgetToken() : saveToken(next)),
    onSuccess: async (_, next) => {
      setToken('');
      show(next === null ? 'Your Hugging Face token was removed.' : 'Your Hugging Face token was saved.', 'ok');
      await queryClient.invalidateQueries({ queryKey: modelsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Panel title="Hugging Face token">
      <form
        aria-label="Hugging Face token"
        className="flex flex-col gap-4"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          change.mutate(token);
        }}
      >
        <p className="text-sm text-muted">
          {saved
            ? 'A token is saved. It is kept sealed and used only for your own downloads.'
            : 'Only needed for gated or private models. Make a read token on huggingface.co under Settings, Access Tokens.'}
        </p>
        <Field label="Access token">
          {(control) => (
            <TextInput
              {...control}
              type="password"
              autoComplete="off"
              placeholder="hf_..."
              value={token}
              onChange={(event) => {
                setToken(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex gap-2">
          <Button type="submit" disabled={change.isPending || token.trim() === ''}>
            Save token
          </Button>
          {saved ? (
            <ConfirmButton
              variant="ghost"
              disabled={change.isPending}
              title="Remove your Hugging Face token?"
              detail="Models that need your permission cannot be downloaded until you save a token again."
              confirm="Remove it"
              danger
              onConfirm={() => {
                change.mutate(null);
              }}
            >
              Remove token
            </ConfirmButton>
          ) : null}
        </div>
      </form>
    </Panel>
  );
}

function StorageUsed({ storage }: { storage: ModelList['storage'] }) {
  return (
    <section aria-label="Your storage" className="flex flex-col gap-3">
      <h2 className="text-md font-medium tracking-tight text-ink">Your storage</h2>
      <Meter label="Storage used" value={storage.used} max={Math.max(storage.quota, 1)} />
      <p className="text-sm text-muted">
        {`You use ${size(storage.used)} of ${size(storage.quota)}. One model may be up to ${size(storage.largest)}.`}
      </p>
    </section>
  );
}

function AddPanel() {
  const [source, setSource] = useState<Source>('hub');
  const [name, setName] = useState('');
  const [repository, setRepository] = useState('');
  const [revision, setRevision] = useState('');
  const [files, setFiles] = useState<File[]>([]);
  const [progress, setProgress] = useState<Progress | null>(null);
  const pickerId = useId();
  const made = useRef<string | null>(null);
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const chosen = chosenFiles(files);
  const total = files.reduce((sum, file) => sum + file.size, 0);
  const add = useMutation({
    mutationFn: () => {
      made.current = null;
      return source === 'hub'
        ? addFromHub(name, repository, revision)
        : addUpload(name, chosen, setProgress, (id) => {
            made.current = id;
          });
    },
    onSuccess: async (id) => {
      show(source === 'hub' ? 'The download started. It goes on even if you close this page.' : 'The files are in.', 'ok');
      await queryClient.invalidateQueries({ queryKey: modelsKey });
      await navigate(`/my-models/${id}`);
    },
    onError: async (error) => {
      setProgress(null);
      show(error.message, 'err');
      await queryClient.invalidateQueries({ queryKey: modelsKey });
      if (made.current !== null) {
        await navigate(`/my-models/${made.current}`);
      }
    },
  });
  return (
    <Panel title="Add a model">
      <form
        aria-label="Add a model"
        className="flex flex-col gap-6"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          add.mutate();
        }}
      >
        <div className="flex">
          <Segmented
            label="Where the model comes from"
            value={source}
            options={[
              { value: 'hub', label: 'Hugging Face' },
              { value: 'upload', label: 'My computer' },
            ]}
            onChange={setSource}
          />
        </div>
        <Field label="Name" hint="Such as qwen-tutor. You call it as private/<name>.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={name}
              onChange={(event) => {
                setName(event.target.value);
              }}
            />
          )}
        </Field>
        {source === 'hub' ? (
          <div className="grid items-start gap-x-5 gap-y-6 sm:grid-cols-2">
            <Field label="Hugging Face model" hint="owner/name, as in the address of the model's page.">
              {(control) => (
                <TextInput
                  {...control}
                  required
                  placeholder="Qwen/Qwen2.5-0.5B-Instruct"
                  value={repository}
                  onChange={(event) => {
                    setRepository(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field label="Version (optional)" hint="A branch, tag or commit. Leave empty for main.">
              {(control) => (
                <TextInput
                  {...control}
                  value={revision}
                  onChange={(event) => {
                    setRevision(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            <label htmlFor={pickerId} className="text-sm font-medium text-ink">
              Model files
            </label>
            <input
              id={pickerId}
              type="file"
              multiple
              className={fileInput}
              aria-describedby={`${pickerId}-hint`}
              onChange={(event) => {
                setFiles(Array.from(event.target.files ?? []));
              }}
            />
            <p id={`${pickerId}-hint`} className="text-xs text-muted">
              {files.length === 0
                ? 'Choose every file in the model folder: config.json, the tokenizer files and the .safetensors weights. Large files are sent in parts and resume if the connection drops.'
                : `${String(files.length)} files, ${size(total)} in all.`}
            </p>
          </div>
        )}
        {progress === null ? null : (
          <div className="flex items-center gap-2 text-sm text-muted">
            <Meter label="Upload progress" value={progress.sent} max={Math.max(progress.total, 1)} />
            {`${size(progress.sent)} of ${size(progress.total)} sent`}
          </div>
        )}
        <div>
          <Button
            type="submit"
            variant="primary"
            busy={add.isPending}
            disabled={add.isPending || name.trim() === '' || (source === 'upload' && files.length === 0)}
          >
            {source === 'hub' ? 'Download' : 'Upload'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}

function ModelTable({ models }: { models: readonly ModelSummary[] }) {
  return (
    <Table
      caption="Your models"
      rows={models}
      rowKey={(model) => model.id}
      columns={[
        {
          header: 'Model',
          cell: (model) => (
            <div className="flex flex-col gap-0.5">
              <Link to={`/my-models/${model.id}`} className="font-medium text-ink no-underline hover:text-action">
                {model.name}
              </Link>
              <span className="font-mono text-xs break-all text-muted">{model.served_name}</span>
            </div>
          ),
        },
        { header: 'State', cell: (model) => <ModelStatePill model={model} /> },
        { header: 'From', cell: (model) => <span className="break-all">{model.repository ?? 'Uploaded'}</span> },
        { header: 'Size', cell: (model) => <span className="whitespace-nowrap">{size(model.bytes)}</span> },
        {
          header: 'Sharing',
          cell: (model) => (model.request === null ? 'Only you' : requestLabels[model.request.state]),
        },
      ]}
    />
  );
}

export default function ModelsPage() {
  const models = useQuery(modelsQuery);
  return (
    <>
      <PageHead
        title="My models"
        subtitle="Add a model and test it privately on your booked GPU."
      />
      <QueryStatus query={models} loading="Loading your models" failure="Your models could not be loaded">
        {(list) => (
          <div className="flex flex-col gap-8">
            {list.models.length === 0 ? (
              <EmptyState
                title="No models yet"
                detail="Add one below. Nobody else can see or call your models unless an administrator approves sharing them."
              />
            ) : (
              <ModelTable models={list.models} />
            )}
            <SplitLayout aside={<StorageUsed storage={list.storage} />}>
              <AddPanel />
              <TokenPanel saved={list.has_token} />
            </SplitLayout>
          </div>
        )}
      </QueryStatus>
    </>
  );
}
