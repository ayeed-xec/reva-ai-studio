import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button, ButtonLink } from '../../../ui/Button';
import { Field, Select, TextInput } from '../../../ui/Field';
import { PageHead } from '../../../ui/PageHead';
import { Pill } from '../../../ui/Pill';
import { Segmented } from '../../../ui/Segmented';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import {
  answersQuery,
  areasQuery,
  gigabytes,
  modelFilesQuery,
  modelPath,
  outcomeWords,
  type ClusterAction,
  type ClusterModelFiles,
  type ClusterOutcome,
  type ClusterServerFiles,
} from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Part } from '../Part';
import { Row, Rows } from '../Rows';
import { ModelCheckSummary } from './ModelCheck';
import { ServeStep } from './ServeStep';
import { UploadSource } from './UploadSource';

type Step = 'source' | 'files' | 'serve' | 'check';

const steps: readonly { id: Step; label: string }[] = [
  { id: 'source', label: 'Bring the files' },
  { id: 'files', label: 'Files ready' },
  { id: 'serve', label: 'Serve it' },
  { id: 'check', label: 'Check it answers' },
];

const transferWords = {
  starting: { label: 'Starting', tone: 'info' },
  running: { label: 'In progress', tone: 'info' },
  done: { label: 'Done', tone: 'ok' },
  failed: { label: 'Failed', tone: 'err' },
} as const;

function isStep(value: string | null): value is Step {
  return steps.some((step) => step.id === value);
}

export default function AddModelPage() {
  const [params, setParams] = useSearchParams();
  const files = useQuery(modelFilesQuery);
  const asked = params.get('step');
  const step: Step = isStep(asked) ? asked : 'source';
  const at = steps.findIndex((each) => each.id === step);
  const folder = params.get('folder') ?? '';

  function go(next: { step: Step; tier: string; folder?: string }) {
    setParams({
      step: next.step,
      tier: next.tier,
      folder: next.folder ?? folder,
    });
  }

  return (
    <>
      <PageHead
        title="Add a model"
        subtitle="From Hugging Face or this computer to a model people can chat with."
        actions={<ButtonLink to="/clusterops/models">Back to model files</ButtonLink>}
      />
      <ConsoleLinks />
      <ol aria-label="Steps to add a model" className="grid grid-cols-2 gap-x-3 gap-y-4 text-sm md:grid-cols-4">
        {steps.map((each, index) => (
          <li
            key={each.id}
            aria-current={each.id === step ? 'step' : undefined}
            className={`border-t-2 pt-3 ${
              index === at
                ? 'border-action font-medium text-ink'
                : index < at
                  ? 'border-action/40 text-muted'
                  : 'border-line text-muted'
            }`}
          >
            {`${String(index + 1)}. ${each.label}`}
          </li>
        ))}
      </ol>
      <QueryStatus
        query={files}
        loading="Loading the serving servers"
        failure="The serving servers could not be loaded"
      >
        {(found) => {
          const tiers = [...new Set(found.servers.map((server) => server.tier))];
          const askedTier = params.get('tier') ?? '';
          const tier = tiers.includes(askedTier) ? askedTier : (tiers[0] ?? '');
          if (tier === '') {
            return (
              <EmptyState
                title="No server belongs to a serving tier"
                detail="Give a server the student or researcher group on the Servers page first."
                action={
                  <ButtonLink variant="primary" to="/clusterops/servers">
                    Go to the servers
                  </ButtonLink>
                }
              />
            );
          }
          const servers = found.servers.filter((server) => server.tier === tier);
          if (step === 'source') {
            return (
              <SourceStep
                files={found}
                tiers={tiers}
                tier={tier}
                servers={servers}
                onTier={(chosen) => {
                  go({ step: 'source', tier: chosen });
                }}
                onReady={(ready) => {
                  go({ step: 'files', tier, folder: ready });
                }}
              />
            );
          }
          if (step === 'files') {
            return (
              <FilesStep
                files={found}
                tier={tier}
                servers={servers}
                folder={folder}
                onBack={() => {
                  go({ step: 'source', tier });
                }}
                onNext={() => {
                  go({ step: 'serve', tier });
                }}
              />
            );
          }
          if (step === 'serve') {
            const check = servers
              .flatMap((server) => server.scan?.folders ?? [])
              .find((each) => each.name === folder)?.check;
            return (
              <ServeStep
                tier={tier}
                folder={folder}
                check={check ?? null}
                onNext={() => {
                  go({ step: 'check', tier });
                }}
              />
            );
          }
          return <CheckStep tier={tier} folder={folder} />;
        }}
      </QueryStatus>
    </>
  );
}

function SourceStep({
  files,
  tiers,
  tier,
  servers,
  onTier,
  onReady,
}: {
  files: ClusterModelFiles;
  tiers: string[];
  tier: string;
  servers: ClusterServerFiles[];
  onTier: (tier: string) => void;
  onReady: (folder: string) => void;
}) {
  const [source, setSource] = useState<'hugging_face' | 'upload'>('hugging_face');
  return (
    <Part title="Bring the files">
      <div className="flex flex-col gap-4">
        <div className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2">
          <Field
            label="Tier that will serve it"
            hint={`The files go to every server of the tier: ${servers.map((server) => server.server).join(', ')}.`}
          >
            {(control) => (
              <Select
                {...control}
                value={tier}
                options={tiers.map((each) => ({ value: each, label: each }))}
                onChange={(event) => {
                  onTier(event.target.value);
                }}
              />
            )}
          </Field>
          <div className="flex min-w-0 flex-wrap md:pt-7">
            <Segmented
              label="Where the model comes from"
              value={source}
              options={[
                { value: 'hugging_face', label: 'Hugging Face' },
                { value: 'upload', label: 'Upload from this computer' },
              ]}
              onChange={setSource}
            />
          </div>
        </div>
        {source === 'hugging_face' ? (
          <HuggingFaceSource servers={servers} tokenSaved={files.hugging_face_token} onReady={onReady} />
        ) : (
          <UploadSource tier={tier} gpuGib={files.gpu_memory_gib} onReady={onReady} />
        )}
      </div>
    </Part>
  );
}

function HuggingFaceSource({
  servers,
  tokenSaved,
  onReady,
}: {
  servers: ClusterServerFiles[];
  tokenSaved: boolean;
  onReady: (folder: string) => void;
}) {
  const [repository, setRepository] = useState('');
  const [folder, setFolder] = useState('');
  const [reviewing, setReviewing] = useState(false);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const [outcomes, setOutcomes] = useState<Record<string, ClusterOutcome>>({});
  const sent = Object.values(outcomes).some((outcome) => outcome === 'done' || outcome === 'partly_done');
  const checkedOnly = Object.values(outcomes).includes('dry_run');

  function review(server: string) {
    setChange({
      kind: 'download_model',
      server,
      repository: repository.trim(),
      folder: folder.trim(),
      dataset: false,
      token_secret: null,
    });
  }

  function restart() {
    setReviewing(false);
    setChange(null);
    setOutcomes({});
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    setReviewing(true);
    const only = servers.length === 1 ? servers[0] : undefined;
    if (only !== undefined) {
      review(only.server);
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <form aria-label="Download from Hugging Face" onSubmit={submit} className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2">
        <Field label="Hugging Face name" hint="Copy it from the model's page, such as Qwen/Qwen2.5-7B-Instruct.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={repository}
              onChange={(event) => {
                setRepository(event.target.value);
                restart();
              }}
            />
          )}
        </Field>
        <Field label="Folder name" hint="Letters, digits, dots, dashes and underscores, such as qwen2.5-7b.">
          {(control) => (
            <TextInput
              {...control}
              required
              value={folder}
              onChange={(event) => {
                setFolder(event.target.value);
                restart();
              }}
            />
          )}
        </Field>
        <p className="text-sm text-muted md:col-span-2">
          {tokenSaved
            ? 'A Hugging Face token is saved, so gated models download too. Accept the licence on the model page first.'
            : 'No Hugging Face token is saved, so only public models download. For a gated model, save a token under Administration, Settings, Connections first.'}
        </p>
        <div className="flex justify-end md:col-span-2">
          <Button type="submit" variant={reviewing ? 'secondary' : 'primary'}>
            Review download
          </Button>
        </div>
      </form>
      {reviewing ? (
        <div className="flex flex-col gap-2">
          <p className="text-sm text-text">
            Review and confirm the download to each server of the tier. Nothing is downloaded until you confirm.
          </p>
          <ul aria-label="Download to each server" className="flex flex-wrap gap-2">
            {servers.map((server) => {
              const outcome = outcomes[server.server];
              return (
                <li key={server.server} className="flex items-center gap-2">
                  <Button
                    variant={outcome === undefined ? 'primary' : 'secondary'}
                    onClick={() => {
                      review(server.server);
                    }}
                  >
                    {`Review download to ${server.server}`}
                  </Button>
                  {outcome === undefined ? null : (
                    <Pill tone={outcomeWords[outcome].tone}>{outcomeWords[outcome].label}</Pill>
                  )}
                </li>
              );
            })}
          </ul>
          {checkedOnly && !sent ? (
            <p role="status" className="text-sm font-medium text-ink">
              Nothing was sent. Turn off practice mode (see Overview) to do this for real.
            </p>
          ) : null}
          {sent ? (
            <div>
              <Button
                onClick={() => {
                  onReady(folder.trim());
                }}
              >
                Next: wait for the files
              </Button>
            </div>
          ) : null}
        </div>
      ) : null}
      {change === null ? null : (
        <ChangePanel
          action={change}
          onClose={() => {
            setChange(null);
          }}
          onApplied={(outcome) => {
            if (change.kind === 'download_model') {
              setOutcomes((seen) => ({ ...seen, [change.server]: outcome }));
            }
          }}
        />
      )}
    </div>
  );
}

function FilesStep({
  files,
  tier,
  servers,
  folder,
  onBack,
  onNext,
}: {
  files: ClusterModelFiles;
  tier: string;
  servers: ClusterServerFiles[];
  folder: string;
  onBack: () => void;
  onNext: () => void;
}) {
  const [change, setChange] = useState<ClusterAction | null>(null);
  const practice = useQuery(areasQuery).data?.dry_run_only === true;
  const found = servers.map((server) => ({
    server,
    entry: server.scan?.folders.find((each) => each.kind === 'model' && each.name === folder),
    transfer: files.transfers.find((each) => each.server === server.server && each.folder === folder),
  }));
  const everywhere = found.every((each) => each.entry !== undefined);
  const check = found.map((each) => each.entry?.check ?? null).find((each) => each !== null) ?? null;
  const ready = everywhere && (check === null || check.ready);
  return (
    <Part title={`Files of ${folder} on the ${tier} tier`} actions={<Button onClick={onBack}>Back</Button>}>
      <div className="flex flex-col gap-4">
        <Rows label="The folder on each server">
          {found.map(({ server, entry, transfer }) => (
            <Row
              key={server.server}
              title={server.server}
              note={transfer?.note ?? undefined}
              status={
                <>
                  {entry === undefined ? <Pill tone="warn">Not there yet</Pill> : <Pill tone="ok">There</Pill>}
                  {transfer === undefined ? null : (
                    <Pill tone={transferWords[transfer.state].tone}>
                      {`${transfer.kind === 'download' ? 'Download' : 'Copy'}: ${transferWords[transfer.state].label}`}
                    </Pill>
                  )}
                </>
              }
              facts={
                <>
                  {entry === undefined ? null : <span className="block">{gigabytes(entry.size_kb * 1024)}</span>}
                  {transfer === undefined || transfer.progress_kb === null
                    ? null
                    : `${gigabytes(transfer.progress_kb * 1024)} so far`}
                </>
              }
              actions={
                <Button
                  size="sm"
                  aria-label={`Check folder sizes on ${server.server}`}
                  onClick={() => {
                    setChange({ kind: 'scan_model_folders', server: server.server });
                  }}
                >
                  Check folder sizes
                </Button>
              }
            />
          ))}
        </Rows>
        {change === null ? null : (
          <ChangePanel
            action={change}
            onClose={() => {
              setChange(null);
            }}
          />
        )}
        {check === null ? (
          <p className="text-sm text-muted">
            When a download or copy finishes, press Check folder sizes: the check reads config.json and says whether the
            model can be served, whether it is an embedding model and how much GPU memory it needs.
          </p>
        ) : (
          <ModelCheckSummary check={check} gpuGib={files.gpu_memory_gib} />
        )}
        <div className="flex flex-wrap-reverse items-center justify-end gap-3">
          {ready ? null : (
            <span className="text-sm text-muted">
              {everywhere
                ? 'Fix what the check lists, then check the folder sizes again.'
                : practice
                  ? 'Practice mode is on, so no download, copy or folder check was sent and the folder will not appear. Turn off practice mode (see Overview) to do this for real.'
                  : 'The folder must be on every server of the tier before it can be served.'}
            </span>
          )}
          <Button variant="primary" disabled={!ready} onClick={onNext}>
            Next: serve it
          </Button>
        </div>
      </div>
    </Part>
  );
}

function CheckStep({ tier, folder }: { tier: string; folder: string }) {
  const answers = useQuery(answersQuery(tier));
  const practice = useQuery(areasQuery).data?.dry_run_only === true;
  return (
    <Part
      title={`Check that the ${tier} tier answers`}
      actions={
        <Button
          onClick={() => {
            void answers.refetch();
          }}
        >
          Check again
        </Button>
      }
    >
      <QueryStatus
        query={answers}
        loading="Asking the tier which models it serves"
        failure="The tier could not be asked"
      >
        {(found) => {
          const listed = found.models.some((model) => model === modelPath(folder) || model.includes(folder));
          return (
            <div className="flex flex-col gap-3 text-sm text-text">
              <p className="flex flex-wrap items-center gap-2">
                {listed ? (
                  <Pill tone="ok">Serving</Pill>
                ) : found.reached ? (
                  <Pill tone="warn">Not listed yet</Pill>
                ) : (
                  <Pill tone="err">No answer</Pill>
                )}
                {found.message}
              </p>
              {listed ? (
                <p>{`${folder} is served on the ${tier} tier. People see it in chat and the model lists within a minute.`}</p>
              ) : practice ? (
                <p className="text-muted">
                  Practice mode is on, so no serving change was sent and the tier will not list {folder}. Turn off
                  practice mode (see Overview) to do this for real.
                </p>
              ) : (
                <p className="text-muted">
                  An engine takes 2 to 10 minutes to load a model. Follow the change on Model serving, then check again.
                  If the engine fails, its log is on Fix a problem.
                </p>
              )}
              <div className="flex flex-wrap gap-2">
                <ButtonLink to="/clusterops/serving">Open model serving</ButtonLink>
                <ButtonLink to="/clusterops/problems">Fix a problem</ButtonLink>
                {listed ? (
                  <ButtonLink variant="primary" to="/clusterops/models">
                    Done
                  </ButtonLink>
                ) : null}
              </div>
            </div>
          );
        }}
      </QueryStatus>
    </Part>
  );
}
