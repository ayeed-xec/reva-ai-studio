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
      <div className="flex flex-col gap-5">
        <p role="alert" className="rounded-box bg-warn-bg px-4 py-3 text-sm font-medium text-warn">
          Copy it now. This is the only time the studio shows it. If you lose it, revoke it and create a new one.
        </p>
        <CopyBlock label="Access key" text={created.secret} />
        <p className="text-sm text-muted">
          It works like your password, so do not share it or put it in a public repository. The safest place is a
          variable in your terminal: opencode and the examples further down this page read it from {KEY_VARIABLE}.
        </p>
        <CopyBlock label="Line for your terminal" text={keyInTerminal(created.secret)} />
        <details>
          <summary className="cursor-pointer text-sm font-medium text-ink">Use it directly in your code</summary>
          <div className="mt-4 flex flex-col gap-4">
            {model === undefined ? (
              <p className="text-sm text-muted">
                Replace {MODEL_PLACEHOLDER} with the name of the class model, shown on the Chat page.
              </p>
            ) : null}
            <CopyBlock label="Python example" text={pythonExample(input)} />
            <CopyBlock label="Command line example" text={curlExample(input)} />
          </div>
        </details>
        <div className="flex justify-end">
          <Button variant="primary" onClick={onDone}>
            I have copied my key
          </Button>
        </div>
      </div>
    </Panel>
  );
}
