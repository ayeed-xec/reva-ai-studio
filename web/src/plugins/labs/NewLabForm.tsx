import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import { currentUserQuery } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { createLab, type Manifest } from './api';
import { ManifestFields, defaultManifest } from './ManifestFields';
import { Steps } from './Steps';

export function NewLabForm() {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [slug, setSlug] = useState('');
  const [title, setTitle] = useState('');
  const [summary, setSummary] = useState('');
  const [manifest, setManifest] = useState<Manifest>(defaultManifest);
  const create = useMutation({
    mutationFn: () => createLab({ slug: slug.trim(), title: title.trim(), summary: summary.trim(), manifest }),
    onSuccess: async ({ id }) => {
      await queryClient.invalidateQueries({ queryKey: ['labs'] });
      await queryClient.invalidateQueries({ queryKey: currentUserQuery.queryKey });
      await navigate(`/teaching/labs/${id}`);
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    create.mutate();
  }

  return (
    <Panel title="Create a lab">
      <form aria-label="New lab" onSubmit={submit} className="flex flex-col gap-3">
        <Steps current={1} />
        <div className="grid gap-3 sm:grid-cols-[10rem_1fr]">
          <Field label="Lab code" hint="A short code your students will see, e.g. G21.">
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={40}
                value={slug}
                onChange={(event) => {
                  setSlug(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Title">
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={120}
                value={title}
                onChange={(event) => {
                  setTitle(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <Field label="Learning objective" hint="One or two sentences. Students read this on the lab page.">
          {(control) => (
            <TextArea
              {...control}
              maxLength={2000}
              value={summary}
              onChange={(event) => {
                setSummary(event.target.value);
              }}
            />
          )}
        </Field>
        <ManifestFields value={manifest} onChange={setManifest} />
        {create.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {create.error.message}
          </p>
        )}
        <div>
          <Button type="submit" variant="primary" disabled={create.isPending}>
            {create.isPending ? 'Creating the lab' : 'Create lab and continue'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}
