import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button, ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { servingQuery, type ClusterAction, type ClusterEngine, type ClusterTier } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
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
  return (
    <>
      <PageHead
        title="Change the models people chat with"
        subtitle="Each tier (Students, Researchers) serves its models through engines. Switch an engine to another model, add or remove one, or change its settings. Changes that take several steps run one step at a time and show where they are."
      />
      <ConsoleLinks />
      {open?.form === 'review' ? <ChangePanel action={open.action} onClose={close} /> : null}
      {open?.form === 'switch' ? (
        <SwitchForm
          engine={open.engine}
          {...(asked !== null && open.tier === asked.tier ? { initial: { modelUrl: asked.prefill.modelUrl, servedName: asked.prefill.servedName } } : {})}
          onReview={review}
          onCancel={close}
        />
      ) : null}
      {open?.form === 'settings' ? <SettingsForm engine={open.engine} onReview={review} onCancel={close} /> : null}
      {open?.form === 'add' ? <AddForm tier={open.tier} onReview={review} onCancel={close} /> : null}
      {askedTier === undefined || asked === null ? null : (
        <AddForm tier={askedTier} prefill={asked.prefill} onReview={review} onCancel={close} />
      )}
      <QueryStatus query={serving} loading="Loading the serving tiers" failure="The serving tiers could not be loaded">
        {(found) => (
          <>
            {found.checks
              .filter((check) => !check.ok)
              .map((check) => (
                <p key={check.label} role="alert" className="text-sm font-medium text-err">
                  {check.detail}
                </p>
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

function TierPanel({
  tier,
  namespace,
  setOpen,
}: {
  tier: ClusterTier;
  namespace: string;
  setOpen: (open: Open) => void;
}) {
  const engineColumns = [
    { header: 'Engine', cell: (engine: ClusterEngine) => engine.name },
    {
      header: 'Model people see',
      cell: (engine: ClusterEngine) => (
        <span className="flex flex-wrap items-center gap-2">
          {engine.served_name ?? engine.model_url ?? 'Not set'}
          {engine.embedding ? <Pill tone="info">Embedding</Pill> : null}
        </span>
      ),
    },
    {
      header: 'Health',
      cell: (engine: ClusterEngine) => health(engine.ready, engine.running ? 1 : 0),
    },
    {
      header: 'Tool calling',
      cell: (engine: ClusterEngine) => engine.tool_parser ?? 'Off',
    },
    {
      header: 'GPU memory',
      cell: (engine: ClusterEngine) =>
        engine.gpu_memory_percent === null ? '' : `${String(engine.gpu_memory_percent)} %`,
      numeric: true,
    },
    {
      header: 'Change',
      cell: (engine: ClusterEngine) => (
        <div className="flex flex-wrap gap-1">
          <Button
            onClick={() => {
              setOpen({ form: 'switch', engine, tier: tier.name });
            }}
          >
            Switch model
          </Button>
          <Button
            onClick={() => {
              setOpen({ form: 'settings', engine, tier: tier.name });
            }}
          >
            Settings
          </Button>
          <Button
            onClick={() => {
              setOpen({
                form: 'review',
                action: {
                  kind: 'scale_engine',
                  engine: engine.name,
                  running: !engine.running,
                },
              });
            }}
          >
            {engine.running ? 'Stop' : 'Start'}
          </Button>
          <Button
            onClick={() => {
              setOpen({
                form: 'review',
                action: { kind: 'remove_engine', engine: engine.name },
              });
            }}
          >
            Remove
          </Button>
        </div>
      ),
    },
  ];
  return (
    <Panel
      title={`${tier.people} tier (${tier.name})`}
      actions={
        tier.engines.length === 0 ? null : (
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
      <div className="flex flex-col gap-3">
        <ul className="flex flex-wrap gap-3 text-sm">
          {tier.parts.map((part) => (
            <li key={part.name} className="flex items-center gap-2">
              {`${part.role} (${part.name})`}
              {health(part.ready, part.wanted)}
              {part.role === 'Router' && part.wanted !== null ? (
                <Button
                  onClick={() => {
                    setOpen({
                      form: 'review',
                      action: {
                        kind: 'restart_service',
                        namespace,
                        service: part.name,
                      },
                    });
                  }}
                >
                  Restart router
                </Button>
              ) : null}
            </li>
          ))}
        </ul>
        {tier.engines.length === 0 ? (
          <EmptyState
            title="This tier serves no model yet"
            detail="The first engine of a tier is set up once with the runbook Set up a model serving tier. After that, add, switch and tune engines here."
            action={
              <ButtonLink variant="primary" to="/clusterops/runbooks">
                Open the runbooks
              </ButtonLink>
            }
          />
        ) : (
          <Table
            caption={`Engines of the ${tier.name} tier`}
            columns={engineColumns}
            rows={tier.engines}
            rowKey={(engine) => engine.name}
          />
        )}
      </div>
    </Panel>
  );
}

function RecentChanges({ changes }: { changes: { id: string; engine: string; note: string; last_at: string }[] }) {
  if (changes.length === 0) {
    return null;
  }
  return (
    <Panel title="Recent serving changes">
      <ul className="flex flex-col gap-1 text-sm">
        {changes.map((change) => (
          <li key={change.id}>{`${change.last_at.slice(0, 16).replace('T', ' ')} ${change.engine}: ${change.note}`}</li>
        ))}
      </ul>
    </Panel>
  );
}
