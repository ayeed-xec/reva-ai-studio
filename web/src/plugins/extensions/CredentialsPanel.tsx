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
        <dl className="divide-y divide-line">
          {items.map((item) => (
            <div
              key={item.label}
              className="grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-4 gap-y-1 py-3 sm:grid-cols-[9rem_minmax(0,1fr)_auto]"
            >
              <dt className="col-span-2 text-sm text-muted sm:col-span-1">{item.label}</dt>
              <dd className="contents">
                <code className="font-mono text-sm break-all text-ink">{item.value}</code>
                <Button
                  size="sm"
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
        <div className="flex justify-end">
          <Button variant="primary" onClick={onDone}>
            I have copied them
          </Button>
        </div>
      </div>
    </Panel>
  );
}
