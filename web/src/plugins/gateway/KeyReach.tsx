import { Panel } from '../../ui/Panel';
import { chatModels, embeddingModels, type GatewayModel } from './api';
import { CopyBlock } from './CopyBlock';

interface KeyReachProps {
  address: string;
  models: readonly GatewayModel[];
}

const inWords = new Intl.ListFormat('en', { style: 'long', type: 'conjunction' });

function reach(models: readonly GatewayModel[]): string {
  const chat = chatModels(models).map((model) => model.id);
  const embedding = embeddingModels(models).map((model) => model.id);
  if (chat.length === 0 && embedding.length === 0) {
    return 'No model is running for you right now. Your key starts working as soon as one is; check this page again later.';
  }
  const uses = [
    ...(chat.length === 0 ? [] : [embedding.length === 0 ? inWords.format(chat) : `${inWords.format(chat)} for chat`]),
    ...(embedding.length === 0 ? [] : [`${inWords.format(embedding)} for embeddings`]),
  ];
  return `Your keys can use ${uses.join(', and ')}. ${
    chat.length === 0 ? '' : 'The chat models are the same ones you can try on the Playground page. '
  }Any tool that works with the OpenAI API can use them at this address.`;
}

export function KeyReach({ address, models }: KeyReachProps) {
  return (
    <Panel title="Where your key works">
      <div className="flex flex-col gap-4">
        <CopyBlock label="Address for your code" text={`${address}/api/gateway/v1`} />
        <p className="text-sm text-muted">{reach(models)}</p>
      </div>
    </Panel>
  );
}
