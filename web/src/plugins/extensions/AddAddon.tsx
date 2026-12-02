import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { install, installationsQuery, type Approval, type Installation, type InstallRequest } from './api';
import { CredentialsPanel } from './CredentialsPanel';
import { ReviewRequest } from './ReviewRequest';

const steps = ['Add', 'Review what it asks for', 'Approve'] as const;

function StepList({ current }: { current: number }) {
  return (
    <ol aria-label="Steps" className="flex flex-wrap gap-4 text-sm">
      {steps.map((step, index) => (
        <li
          key={step}
          aria-current={index === current ? 'step' : undefined}
          className={index === current ? 'font-semibold text-ink' : 'text-muted'}
        >
          {`${String(index + 1)} ${step}`}
        </li>
      ))}
    </ol>
  );
}

function parsedManifest(text: string): InstallRequest | Error {
  try {
    const manifest: unknown = JSON.parse(text);
    if (typeof manifest !== 'object' || manifest === null || Array.isArray(manifest)) {
      return new Error('The pasted text is not a plugin.json object. Paste the whole file, starting with {.');
    }
    return { manifest: { ...manifest } };
  } catch {
    return new Error('The pasted text is not valid JSON. Paste the whole plugin.json file.');
  }
}

function AddressForm({ onAdded }: { onAdded: (installation: Installation) => void }) {
  const queryClient = useQueryClient();
  const [address, setAddress] = useState('');
  const [pasted, setPasted] = useState('');
  const add = useMutation({
    mutationFn: () => {
      if (pasted.trim() === '') {
        return install({ manifest_url: address.trim() });
      }
      const request = parsedManifest(pasted);
      return request instanceof Error ? Promise.reject(request) : install(request);
    },
    onSuccess: async (installation) => {
      onAdded(installation);
      await queryClient.invalidateQueries({ queryKey: installationsQuery.queryKey });
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    add.mutate();
  }

  return (
    <form aria-label="Add an add-on" onSubmit={submit} className="flex flex-col gap-4">
      <Field
        label="Add-on address"
        hint="The address its developer gave you, such as https://addons.example.edu/attendance/plugin.json."
      >
        {(control) => (
          <TextInput
            {...control}
            type="url"
            required={pasted.trim() === ''}
            value={address}
            onChange={(event) => {
              setAddress(event.target.value);
            }}
          />
        )}
      </Field>
      <details className="text-sm">
        <summary className="cursor-pointer text-text">Paste its plugin.json instead</summary>
        <div className="mt-2">
          <Field label="plugin.json" hint="Use this when the add-on is not reachable yet. The address above is then ignored.">
            {(control) => (
              <TextArea
                {...control}
                value={pasted}
                onChange={(event) => {
                  setPasted(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
      </details>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted">Adding it does not turn it on. You review what it asks for next.</p>
        <Button type="submit" variant="primary" disabled={add.isPending}>
          {add.isPending ? 'Checking the add-on' : 'Continue'}
        </Button>
      </div>
      {add.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {add.error.message}
        </p>
      )}
    </form>
  );
}

interface AddAddonProps {
  waiting: Installation | null;
  onClose: () => void;
}

export function AddAddon({ waiting, onClose }: AddAddonProps) {
  const [added, setAdded] = useState<Installation | null>(waiting);
  const [approval, setApproval] = useState<Approval | null>(null);

  if (approval !== null) {
    return (
      <>
        <StepList current={2} />
        <CredentialsPanel name={approval.installation.name} credentials={approval.credentials} onDone={onClose} />
      </>
    );
  }
  return (
    <Panel
      title={added === null ? 'Add an add-on' : `Review ${added.name}`}
      actions={<Button onClick={onClose}>Cancel</Button>}
    >
      <div className="flex flex-col gap-4">
        <StepList current={added === null ? 0 : 1} />
        {added === null ? (
          <AddressForm onAdded={setAdded} />
        ) : (
          <ReviewRequest installation={added} onApproved={setApproval} />
        )}
      </div>
    </Panel>
  );
}
