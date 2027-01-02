import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { Field, Select, TextInput } from '../../../ui/Field';
import { Segmented } from '../../../ui/Segmented';
import { ChangePanel } from '../actions/ChangePanel';
import { modelPath, servingQuery, type ClusterAction, type ClusterModelCheck, type ClusterTier } from '../api';
import { Part } from '../Part';
import { ChangeProgress } from '../serving/ChangeProgress';
import { AddForm, SwitchForm, type ModelDraft } from '../serving/EngineForms';

export function ServeStep({
  tier,
  folder,
  check,
  onNext,
}: {
  tier: string;
  folder: string;
  check: ClusterModelCheck | null;
  onNext: () => void;
}) {
  const serving = useQuery(servingQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const initial: Partial<ModelDraft> = {
    modelUrl: modelPath(folder),
    servedName: folder,
    embedding: check?.embedding ?? false,
  };
  return (
    <Part title={`Serve ${folder} on the ${tier} tier`}>
      <QueryStatus
        query={serving}
        loading="Loading the tier's engines"
        failure="The tier's engines could not be loaded"
      >
        {(found) => {
          const known = found.tiers.find((each) => each.name === tier);
          const running = found.changes.filter(
            (each) => each.tier === tier && (each.state === 'running' || each.state === 'stopped'),
          );
          return (
            <div className="flex flex-col gap-6">
              {running.map((each) => (
                <ChangeProgress key={each.id} change={each} />
              ))}
              {change === null ? null : (
                <ChangePanel
                  action={change}
                  onClose={() => {
                    setChange(null);
                  }}
                />
              )}
              {known === undefined ? (
                <p className="text-sm text-text">
                  {`The ${tier} tier has no engines yet. Set the tier up first with the runbook Set up a model serving tier.`}
                </p>
              ) : (
                <ServeChoice tier={known} initial={initial} onReview={setChange} />
              )}
              <div className="flex justify-end">
                <Button onClick={onNext}>
                  Next: check it answers
                </Button>
              </div>
            </div>
          );
        }}
      </QueryStatus>
    </Part>
  );
}

function ServeChoice({
  tier,
  initial,
  onReview,
}: {
  tier: ClusterTier;
  initial: Partial<ModelDraft>;
  onReview: (action: ClusterAction) => void;
}) {
  const [how, setHow] = useState<'replace' | 'add'>('replace');
  const [engine, setEngine] = useState(tier.engines[0]?.name ?? '');
  const [name, setName] = useState(`${tier.name}-${initial.servedName ?? 'model'}`);
  const [copyFrom, setCopyFrom] = useState(tier.engines[0]?.name ?? '');
  const chosen = tier.engines.find((each) => each.name === engine);
  const engines = tier.engines.map((each) => ({
    value: each.name,
    label: `${each.name} (${each.served_name ?? 'nothing'})`,
  }));
  return (
    <div className="flex flex-col gap-5">
      <div className="flex flex-wrap">
        <Segmented
        label="How to serve it"
        value={how}
        options={[
          { value: 'replace', label: 'Replace the model of an engine' },
          { value: 'add', label: 'Add an engine' },
        ]}
        onChange={setHow}
      />
      </div>
      {how === 'replace' ? (
        <>
          <Field label="Engine" hint="Its current model stops being served while the engine reloads.">
            {(control) => (
              <Select
                {...control}
                value={engine}
                options={engines}
                onChange={(event) => {
                  setEngine(event.target.value);
                }}
              />
            )}
          </Field>
          {chosen === undefined ? null : (
            <SwitchForm key={chosen.name} engine={chosen} initial={initial} onReview={onReview} />
          )}
        </>
      ) : (
        <>
          <p className="text-sm text-text">
            A new engine needs a free GPU and a model volume with its own name. First make the volume, like the one of
            an engine already on the tier; then review the new engine.
          </p>
          <div className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2">
            <Field label="New engine name" hint="Lowercase letters, digits and dashes.">
              {(control) => (
                <TextInput
                  {...control}
                  value={name}
                  onChange={(event) => {
                    setName(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field label="Copy volume, server and image from" hint="Only engines of this tier are offered.">
              {(control) => (
                <Select
                  {...control}
                  value={copyFrom}
                  options={engines}
                  onChange={(event) => {
                    setCopyFrom(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
          <div>
            <Button
              onClick={() => {
                onReview({
                  kind: 'add_model_volume',
                  engine: name.trim(),
                  copy_from: copyFrom,
                });
              }}
            >
              {`Review model volume ${name.trim()}`}
            </Button>
          </div>
          <AddForm
            key={`${name}/${copyFrom}`}
            tier={tier}
            name={name.trim()}
            copyFrom={copyFrom}
            initial={initial}
            onReview={onReview}
          />
        </>
      )}
    </div>
  );
}
