import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { StudioApiError } from '../../api/client';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { AccessKeyForm } from './AccessKeyForm';
import { AccessKeyTable } from './AccessKeyTable';
import {
  accessKeyGuideQuery,
  accessKeysQuery,
  chatModels,
  embeddingModels,
  playgroundModelsQuery,
  type CreatedAccessKey,
} from './api';
import { DeveloperGuide } from './DeveloperGuide';
import { EmbeddingsSnippet } from './EmbeddingsSnippet';
import { baseUrlOf } from './keyExamples';
import { KeyReach } from './KeyReach';
import { NewAccessKey } from './NewAccessKey';
import { useAudience } from '../../shell/audience';

const USUAL_RULES = { defaultDays: 90, maxDays: 180 };

type Step = { kind: 'list' } | { kind: 'form' } | { kind: 'created'; key: CreatedAccessKey };

export default function AccessKeysPage() {
  const keys = useQuery(accessKeysQuery);
  const models = useQuery(playgroundModelsQuery);
  const guide = useQuery(accessKeyGuideQuery);
  const mostKeys = guide.data?.keys_per_person;
  const baseUrl = baseUrlOf(guide.data?.base_url);
  const rules =
    guide.data === undefined
      ? USUAL_RULES
      : { defaultDays: guide.data.default_lifetime_days, maxDays: guide.data.max_lifetime_days };
  const full = (count: number) => mostKeys !== undefined && count >= mostKeys;
  const [step, setStep] = useState<Step>({ kind: 'list' });
  const modelWords = useAudience() === 'student' ? 'the class model' : 'the studio models your role may use';
  const refused = keys.error instanceof StudioApiError && keys.error.status === 403;
  const showList = () => {
    setStep({ kind: 'list' });
  };
  const showForm = () => {
    setStep({ kind: 'form' });
  };

  return (
    <>
      <PageHead
        title="Access keys"
        subtitle={`An access key lets your own code and coding tools, such as opencode, VS Code or a Python script, use ${modelWords}. Treat it like a password.`}
        actions={
          step.kind === 'list' && keys.data !== undefined && keys.data.length > 0 ? (
            <Button variant="primary" disabled={full(keys.data.length)} onClick={showForm}>
              Create an access key
            </Button>
          ) : undefined
        }
      />
      {step.kind === 'created' ? (
        <NewAccessKey
          created={step.key}
          baseUrl={baseUrl}
          model={chatModels(models.data ?? [])[0]?.id}
          onDone={showList}
        />
      ) : null}
      {step.kind === 'form' ? (
        <AccessKeyForm
          rules={rules}
          onCancel={showList}
          onCreated={(key) => {
            setStep({ kind: 'created', key });
          }}
        />
      ) : null}
      <QueryStatus query={keys} loading="Loading your access keys" failure="Your access keys could not be loaded">
        {(list) =>
          list.length === 0 ? (
            step.kind === 'list' ? (
              <EmptyState
                title="You have no access keys yet"
                detail={`An access key lets your own code, on your laptop, in VS Code or in a notebook, use ${modelWords} without signing in here. Create one to get started.`}
                action={
                  <Button variant="primary" onClick={showForm}>
                    Create an access key
                  </Button>
                }
              />
            ) : null
          ) : (
            <Panel title="Your access keys" flush>
              <AccessKeyTable keys={list} />
              {full(list.length) ? (
                <p className="border-t border-line px-4 py-3 text-sm text-muted">
                  You have {String(list.length)} access keys, the most allowed. Revoke one you no longer use to create
                  another.
                </p>
              ) : null}
            </Panel>
          )
        }
      </QueryStatus>
      {refused ? null : (
        <QueryStatus query={models} loading="Loading the models your key can use" failure="The models your key can use could not be loaded">
          {(served) => (
            <>
              <KeyReach baseUrl={baseUrl} models={served} />
              <DeveloperGuide baseUrl={baseUrl} models={served} guide={guide.data} />
              <EmbeddingsSnippet baseUrl={baseUrl} model={embeddingModels(served)[0]?.id} />
            </>
          )}
        </QueryStatus>
      )}
    </>
  );
}
