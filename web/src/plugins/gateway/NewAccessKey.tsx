import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import type { CreatedAccessKey } from './api';
import { CopyBlock } from './CopyBlock';
import { curlExample, MODEL_PLACEHOLDER, pythonExample } from './keyExamples';

interface NewAccessKeyProps {
  created: CreatedAccessKey;
  model: string | undefined;
  onDone: () => void;
}

export function NewAccessKey({ created, model, onDone }: NewAccessKeyProps) {
  const input = { address: window.location.origin, secret: created.secret, model };
  return (
    <Panel title={`Your access key "${created.name}" is ready`}>
      <div className="flex flex-col gap-4">
        <p role="alert" className="rounded-box border border-line-strong bg-side p-3 text-sm font-medium text-ink">
          Copy it now. This is the only time the studio shows it. If you lose it, revoke it and create a new one.
        </p>
        <CopyBlock label="Access key" text={created.secret} />
        <p className="text-sm text-muted">
          Paste it into your own code like this. It works like your password, so do not share it or put it in a public
          repository.
        </p>
        {model === undefined ? (
          <p className="text-sm text-muted">
            Replace {MODEL_PLACEHOLDER} with the name of the class model, shown on the Playground page.
          </p>
        ) : null}
        <CopyBlock label="Python example" text={pythonExample(input)} />
        <CopyBlock label="Command line example" text={curlExample(input)} />
        <div>
          <Button variant="primary" onClick={onDone}>
            I have copied my key
          </Button>
        </div>
      </div>
    </Panel>
  );
}
