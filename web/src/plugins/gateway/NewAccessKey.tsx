import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import type { CreatedAccessKey } from './api';
import { CopyBlock } from './CopyBlock';
import { curlExample, keyInTerminal, KEY_VARIABLE, MODEL_PLACEHOLDER, pythonExample } from './keyExamples';

interface NewAccessKeyProps {
  created: CreatedAccessKey;
  baseUrl: string;
  model: string | undefined;
  onDone: () => void;
}

export function NewAccessKey({ created, baseUrl, model, onDone }: NewAccessKeyProps) {
  const input = { baseUrl, secret: created.secret, model };
  return (
    <Panel title={`Your access key "${created.name}" is ready`}>
      <div className="flex flex-col gap-4">
        <p role="alert" className="rounded-box border border-line-strong bg-side p-3 text-sm font-medium text-ink">
          Copy it now. This is the only time the studio shows it. If you lose it, revoke it and create a new one.
        </p>
        <CopyBlock label="Access key" text={created.secret} />
        <p className="text-sm text-muted">
          It works like your password, so do not share it or put it in a public repository. The safest place is a
          variable in your terminal: opencode and the examples further down this page read it from {KEY_VARIABLE}.
        </p>
        <CopyBlock label="Line for your terminal" text={keyInTerminal(created.secret)} />
        <p className="text-sm text-muted">Or paste it straight into your own code like this.</p>
        {model === undefined ? (
          <p className="text-sm text-muted">
            Replace {MODEL_PLACEHOLDER} with the name of the class model, shown on the Chat page.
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
