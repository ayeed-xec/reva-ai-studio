import { Panel } from '../../ui/Panel';
import { CopyBlock } from './CopyBlock';
import { embeddingsExample, KEY_PLACEHOLDER } from './keyExamples';

interface EmbeddingsSnippetProps {
  address: string;
  model: string | undefined;
}

export function EmbeddingsSnippet({ address, model }: EmbeddingsSnippetProps) {
  return (
    <Panel title="Use embeddings in your notebook">
      <div className="flex flex-col gap-4">
        <p className="text-sm text-muted">
          An embedding turns a piece of text into a list of numbers, so texts with similar meaning sit close together.
          Use it for retrieval and semantic search: embed your passages once, embed each question, and pick the
          passages nearest to it. Send up to 256 texts at a time, each up to about 8,000 tokens.
        </p>
        {model === undefined ? (
          <p className="text-sm text-muted">
            No embedding model is running for you right now. The example works as soon as one is listed above.
          </p>
        ) : null}
        <CopyBlock
          label="Python embeddings example"
          text={embeddingsExample({ address, secret: KEY_PLACEHOLDER, model })}
        />
        <p className="text-sm text-muted">Replace {KEY_PLACEHOLDER} with one of your access keys.</p>
      </div>
    </Panel>
  );
}
