import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId, useState, type FormEvent } from 'react';
import { Link, useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Meter } from '../../ui/Meter';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Segmented } from '../../ui/Segmented';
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
        className="flex flex-col gap-3"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          change.mutate(token);
        }}
      >
        <p className="text-sm text-muted">
          {saved
            ? 'A token is saved. It is kept sealed and used only for your own downloads, such as gated models you accepted the licence for.'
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
          <Button type="submit" variant="primary" disabled={change.isPending || token.trim() === ''}>
            Save token
          </Button>
          {saved ? (
            <Button
              disabled={change.isPending}
              onClick={() => {
                change.mutate(null);
              }}
            >
              Remove token
            </Button>
          ) : null}
        </div>
      </form>
    </Panel>
  );
}

function AddPanel({ list }: { list: ModelList }) {
  const [source, setSource] = useState<Source>('hub');
  const [name, setName] = useState('');
  const [repository, setRepository] = useState('');
  const [revision, setRevision] = useState('');
  const [files, setFiles] = useState<File[]>([]);
  const [progress, setProgress] = useState<Progress | null>(null);
  const pickerId = useId();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const chosen = chosenFiles(files);
  const total = files.reduce((sum, file) => sum + file.size, 0);
  const add = useMutation({
    mutationFn: () => (source === 'hub' ? addFromHub(name, repository, revision) : addUpload(name, chosen, setProgress)),
    onSuccess: async (id) => {
      show(source === 'hub' ? 'The download started. It goes on even if you close this page.' : 'The files are in.', 'ok');
      await queryClient.invalidateQueries({ queryKey: modelsKey });
      await navigate(`/my-models/${id}`);
    },
    onError: async (error) => {
      setProgress(null);
      show(error.message, 'err');
      await queryClient.invalidateQueries({ queryKey: modelsKey });
    },
  });
  return (
    <Panel title="Add a model">
      <form
        aria-label="Add a model"
        className="flex flex-col gap-3"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          add.mutate();
        }}
      >
        <Segmented
          label="Where the model comes from"
          value={source}
          options={[
            { value: 'hub', label: 'From Hugging Face' },
            { value: 'upload', label: 'From my computer' },
          ]}
          onChange={setSource}
        />
        <Field label="Name" hint="Your own name for it, such as qwen-tutor. You call it as private/<name>.">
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
          <>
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
          </>
        ) : (
          <div className="flex flex-col gap-1">
            <label htmlFor={pickerId} className="text-xs font-semibold text-ink">
              Model files
            </label>
            <input
              id={pickerId}
              type="file"
              multiple
              className="text-sm"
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
        <p className="text-xs text-muted">
          {`You use ${size(list.storage.used)} of ${size(list.storage.quota)}. One model may be up to ${size(list.storage.largest)}.`}
        </p>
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
            <Link to={`/my-models/${model.id}`} className="font-medium text-action">
              {model.name}
            </Link>
          ),
        },
        { header: 'Call it as', cell: (model) => <span className="font-mono">{model.served_name}</span> },
        { header: 'From', cell: (model) => model.repository ?? 'Uploaded' },
        { header: 'State', cell: (model) => <ModelStatePill model={model} /> },
        { header: 'Size', cell: (model) => size(model.bytes), numeric: true },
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
        subtitle="Bring a model from Hugging Face or your computer, test it on your booked GPU where only you can call it, and ask an administrator if others should use it."
      />
      <QueryStatus query={models} loading="Loading your models" failure="Your models could not be loaded">
        {(list) => (
          <div className="flex flex-col gap-4">
            {list.models.length === 0 ? (
              <EmptyState
                title="No models yet"
                detail="Add one below. Nobody else can see or call your models unless an administrator approves sharing them."
              />
            ) : (
              <ModelTable models={list.models} />
            )}
            <div className="grid gap-4 lg:grid-cols-2">
              <AddPanel list={list} />
              <TokenPanel saved={list.has_token} />
            </div>
          </div>
        )}
      </QueryStatus>
    </>
  );
}
