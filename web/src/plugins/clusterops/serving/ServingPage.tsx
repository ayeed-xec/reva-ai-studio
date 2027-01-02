import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button, ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { formatDateTime } from '../../../ui/formatDate';
import { ChangePanel } from '../actions/ChangePanel';
import { servingQuery, type ClusterAction, type ClusterEngine, type ClusterTier } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { InView } from '../InView';
import { Notice } from '../Notice';
import { Row, Rows } from '../Rows';
import { ChangeProgress } from './ChangeProgress';
import { AddForm, SettingsForm, SwitchForm, type AddPrefill } from './EngineForms';

type Open =
  | { form: 'switch' | 'settings'; engine: ClusterEngine; tier: string }
  | { form: 'add'; tier: ClusterTier }
  | { form: 'review'; action: ClusterAction };

function health(ready: number, wanted: number | null) {
  if (wanted === null) {
    return <Pill tone="err">Missing</Pill>;
  }
  if (wanted === 0) {
    return <Pill>Stopped</Pill>;
  }
  return ready >= wanted ? <Pill tone="ok">Ready</Pill> : <Pill tone="warn">Starting</Pill>;
}

function askedToAdd(params: URLSearchParams): { tier: string; prefill: AddPrefill } | null {
  const tier = params.get('add');
  const servedName = params.get('served_name');
  const modelUrl = params.get('model_url');
  if (tier === null || servedName === null || modelUrl === null) {
    return null;
  }
  return { tier, prefill: { engine: params.get('engine') ?? '', modelUrl, servedName } };
}

export default function ServingPage() {
  const serving = useQuery(servingQuery);
  const [params, setParams] = useSearchParams();
  const asked = askedToAdd(params);
  const [open, setOpen] = useState<Open | null>(null);
  const close = () => {
    setOpen(null);
    if (asked !== null) {
      setParams({});
    }
  };
  const askedTier =
    asked === null || open !== null ? undefined : serving.data?.tiers.find((tier) => tier.name === asked.tier);
  const review = (action: ClusterAction) => {
    setOpen({ form: 'review', action });
  };
  const formKey = open === null ? 'asked' : open.form;
  const form = openForm();

  function openForm() {
    if (open === null) {
      return askedTier === undefined || asked === null ? null : (
        <AddForm tier={askedTier} prefill={asked.prefill} onReview={review} onCancel={close} />
      );
    }
    switch (open.form) {
      case 'review':
        return <ChangePanel action={open.action} onClose={close} />;
      case 'switch':
        return (
          <SwitchForm
            key={open.engine.name}
            engine={open.engine}
            {...(asked !== null && open.tier === asked.tier
              ? { initial: { modelUrl: asked.prefill.modelUrl, servedName: asked.prefill.servedName } }
              : {})}
            onReview={review}
            onCancel={close}
          />
        );
      case 'settings':
        return <SettingsForm key={open.engine.name} engine={open.engine} onReview={review} onCancel={close} />;
      case 'add':
        return <AddForm key={open.tier.name} tier={open.tier} onReview={review} onCancel={close} />;
    }
  }

  return (
    <>
      <PageHead
        title="Model serving"
        subtitle="The models people chat with. Each tier serves them through its engines."
      />
      <ConsoleLinks />
      {form === null ? null : <InView key={formKey}>{form}</InView>}
      <QueryStatus query={serving} loading="Loading the serving tiers" failure="The serving tiers could not be loaded">
        {(found) => (
          <>
            {found.checks
              .filter((check) => !check.ok)
              .map((check) => (
                <Notice key={check.label} tone="err" role="alert">
                  {check.detail}
                </Notice>
              ))}
            {found.changes
              .filter((change) => change.state === 'running' || change.state === 'stopped')
              .map((change) => (
                <ChangeProgress key={change.id} change={change} />
              ))}
            {found.tiers.map((tier) => (
              <TierPanel key={tier.name} tier={tier} namespace={found.namespace} setOpen={setOpen} />
            ))}
            <RecentChanges
              changes={found.changes.filter((change) => change.state === 'finished' || change.state === 'closed')}
            />
          </>
        )}
      </QueryStatus>
    </>
  );
}

function EngineRow({
  engine,
  tier,
  setOpen,
}: {
  engine: ClusterEngine;
  tier: ClusterTier;
  setOpen: (open: Open) => void;
}) {
  return (
    <Row
      title={engine.served_name ?? engine.model_url ?? 'Not set'}
      code={engine.name}
      status={
        <>
          {health(engine.ready, engine.running ? 1 : 0)}
          {engine.embedding ? <Pill tone="info">Embedding</Pill> : null}
        </>
      }
      facts={
        <>
          <span className="block">{`Tool calling: ${engine.tool_parser ?? 'Off'}`}</span>
          {engine.gpu_memory_percent === null ? null : `GPU memory: ${String(engine.gpu_memory_percent)} %`}
        </>
      }
      actions={
        <>
          <Button
            size="sm"
            onClick={() => {
              setOpen({ form: 'switch', engine, tier: tier.name });
            }}
          >
            Switch model
          </Button>
          <Button
            size="sm"
            onClick={() => {
              setOpen({ form: 'settings', engine, tier: tier.name });
            }}
          >
            Settings
          </Button>
          <Button
            size="sm"
            onClick={() => {
              setOpen({ form: 'review', action: { kind: 'scale_engine', engine: engine.name, running: !engine.running } });
            }}
          >
            {engine.running ? 'Stop' : 'Start'}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            onClick={() => {
              setOpen({ form: 'review', action: { kind: 'remove_engine', engine: engine.name } });
            }}
          >
            Remove
          </Button>
        </>
      }
    />
  );
}

function TierPanel({
  tier,
  namespace,
  setOpen,
}: {
  tier: ClusterTier;
  namespace: string;
  setOpen: (open: Open) => void;
}) {
  return (
    <Panel
      title={`${tier.people} tier`}
      flush
      actions={
        tier.engines.length === 0 ? (
          <ButtonLink to="/clusterops/runbooks">Open the runbooks</ButtonLink>
        ) : (
          <Button
            onClick={() => {
              setOpen({ form: 'add', tier });
            }}
          >
            Add an engine
          </Button>
        )
      }
    >
      {tier.engines.length === 0 ? (
        <p className="max-w-[72ch] px-6 pb-4 text-sm text-muted">
          This tier serves no model yet. Its first engine is set up once with the runbook Set up a model serving tier.
          After that, add, switch and tune engines here.
        </p>
      ) : (
        <Rows label={`Engines of the ${tier.name} tier`}>
          {tier.engines.map((engine) => (
            <EngineRow key={engine.name} engine={engine} tier={tier} setOpen={setOpen} />
          ))}
        </Rows>
      )}
      {tier.parts.length === 0 ? null : (
        <ul
          aria-label={`Parts of the ${tier.name} tier`}
          className="mx-6 mt-2 mb-4 flex flex-wrap items-center gap-x-10 gap-y-4 border-t border-line/70 pt-5 text-sm"
        >
          {tier.parts.map((part) => (
            <li key={part.name} className="flex flex-wrap items-center gap-3">
              <span className="flex flex-col">
                <span className="text-ink">{part.role}</span>
                <span className="font-mono text-xs text-muted">{part.name}</span>
              </span>
              {health(part.ready, part.wanted)}
              {part.role === 'Router' && part.wanted !== null ? (
                <Button
                  size="sm"
                  onClick={() => {
                    setOpen({
                      form: 'review',
                      action: { kind: 'restart_service', namespace, service: part.name },
                    });
                  }}
                >
                  Restart router
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
      )}
    </Panel>
  );
}

function RecentChanges({ changes }: { changes: { id: string; engine: string; note: string; last_at: string }[] }) {
  if (changes.length === 0) {
    return null;
  }
  return (
    <Panel title="Recent serving changes" flush>
      <Rows label="Recent serving changes">
        {changes.map((change) => (
          <Row key={change.id} title={change.note} code={change.engine} facts={formatDateTime(change.last_at)} />
        ))}
      </Rows>
    </Panel>
  );
}
