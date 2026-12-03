import { Panel } from '../../ui/Panel';
import { CopyBlock } from './CopyBlock';

interface KeyReachProps {
  address: string;
  models: readonly string[];
}

const inWords = new Intl.ListFormat('en', { style: 'long', type: 'conjunction' });

export function KeyReach({ address, models }: KeyReachProps) {
  return (
    <Panel title="Where your key works">
      <div className="flex flex-col gap-4">
        <CopyBlock label="Address for your code" text={`${address}/api/gateway/v1`} />
        <p className="text-sm text-muted">
          {models.length === 0
            ? 'No model is running for you right now. Your key starts working as soon as one is; check this page again later.'
            : `Your keys can use ${inWords.format(models)}. These are the same models you can try on the Playground page, and any tool that works with the OpenAI API can use them at this address.`}
        </p>
      </div>
    </Panel>
  );
}
