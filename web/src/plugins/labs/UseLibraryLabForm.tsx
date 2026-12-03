import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { copyLibraryLab, type LibraryLabVersion } from './libraryApi';
import { slugFromLibraryId, slugPattern } from './libraryLabels';

export function UseLibraryLabForm({ lab }: { lab: LibraryLabVersion }) {
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [slug, setSlug] = useState(() => slugFromLibraryId(lab.id));
  const [title, setTitle] = useState(lab.manifest.title);
  const planned = lab.manifest.status === 'planned';
  const trimmedSlug = slug.trim();
  const slugProblem =
    trimmedSlug === '' || slugPattern.test(trimmedSlug)
      ? undefined
      : 'Use 1 to 40 letters, digits or hyphens, with no spaces.';
  const copy = useMutation({
    mutationFn: () => copyLibraryLab(lab.id, lab.version, { slug: trimmedSlug, title: title.trim() }),
    onSuccess: async ({ id }) => {
      await queryClient.invalidateQueries({ queryKey: ['labs'] });
      await navigate(`/teaching/labs/${id}`);
    },
  });
  const missing = trimmedSlug === '' || title.trim() === '';

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (planned || missing || slugProblem !== undefined) {
      return;
    }
    copy.mutate();
  }

  function blockedReason() {
    if (planned) {
      return 'This lab is planned: its notebook and checks are not in the library yet, so it cannot be used. Read it now and use it once an administrator uploads the finished lab.';
    }
    if (missing) {
      return 'Give your copy a lab code and a title to continue.';
    }
    return slugProblem;
  }

  const reason = blockedReason();
  return (
    <Panel title="Use this lab">
      <form aria-label="Use this lab" onSubmit={submit} className="flex flex-col gap-3">
        <p className="text-sm text-text">
          This makes your own copy as version 1. Students get the starter notebook; the solution and checks stay with
          you and grading. You can edit it and publish it to a batch as usual.
        </p>
        {lab.version === lab.latest_version ? null : (
          <p className="text-sm text-muted">
            {`You are copying library version ${String(lab.version)}. The newest is version ${String(lab.latest_version)}.`}
          </p>
        )}
        <div className="grid gap-3 sm:grid-cols-[12rem_1fr]">
          <Field
            label="Lab code"
            hint="A short code your students will see, 1 to 40 letters, digits or hyphens."
            error={slugProblem}
          >
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={40}
                disabled={planned}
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
                disabled={planned}
                value={title}
                onChange={(event) => {
                  setTitle(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        {copy.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {copy.error.message}
          </p>
        )}
        {reason === undefined || reason === slugProblem ? null : <p className="text-sm text-muted">{reason}</p>}
        <div>
          <Button type="submit" variant="primary" disabled={reason !== undefined || copy.isPending}>
            {copy.isPending ? 'Making your copy' : 'Use this lab'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}
