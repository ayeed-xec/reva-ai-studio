import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import type { Credentials } from './api';

interface CredentialsPanelProps {
  name: string;
  credentials: Credentials;
  onDone: () => void;
}

export function CredentialsPanel({ name, credentials, onDone }: CredentialsPanelProps) {
  const showToast = useToasts((state) => state.show);
  const items = [
    { label: 'Studio address', value: credentials.host_url },
    { label: 'Access key', value: credentials.installation_token },
    { label: 'Signing secret', value: credentials.webhook_secret },
  ];

  function copy(label: string, value: string) {
    navigator.clipboard.writeText(value).then(
      () => {
        showToast(`Copied the ${label.toLowerCase()}.`, 'ok');
      },
      () => {
        showToast(`Could not copy the ${label.toLowerCase()}. Select it and copy it by hand.`, 'err');
      },
    );
  }

  return (
    <Panel title={`${name} is on`}>
      <div className="flex flex-col gap-4">
        <p className="text-sm font-medium text-ink">
          These are shown once. Copy them now and give them to whoever runs the add-on.
        </p>
        <dl className="flex flex-col gap-3">
          {items.map((item) => (
            <div key={item.label} className="flex flex-col gap-1">
              <dt className="text-xs font-semibold text-ink">{item.label}</dt>
              <dd className="flex flex-wrap items-center gap-2">
                <code className="break-all rounded-box bg-side px-2 py-1 font-mono text-sm text-text">{item.value}</code>
                <Button
                  aria-label={`Copy the ${item.label.toLowerCase()}`}
                  onClick={() => {
                    copy(item.label, item.value);
                  }}
                >
                  Copy
                </Button>
              </dd>
            </div>
          ))}
        </dl>
        <div>
          <Button variant="primary" onClick={onDone}>
            I have copied them
          </Button>
        </div>
      </div>
    </Panel>
  );
}
