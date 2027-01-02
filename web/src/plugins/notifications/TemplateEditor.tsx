import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { ConfirmDialog } from '../../ui/Dialog';
import { Field, TextArea, TextInput } from '../../ui/Field';
import type { NotificationTemplate, TemplateDraft } from './api';
import { topicName } from './topics';

interface TemplateEditorProps {
  template: NotificationTemplate | null;
  taken: readonly string[];
  onEdited: (edited: boolean) => void;
  saving: boolean;
  failure: string | undefined;
  onSave: (draft: TemplateDraft) => void;
  onCancel: () => void;
}

function valuesIn(text: string) {
  return new Set([...text.matchAll(/\{\{\s*([a-z][a-z0-9_]*)\s*\}\}/g)].map((found) => found[1] ?? ''));
}

function written(names: Iterable<string>) {
  return [...names].map((name) => `{{${name}}}`).join(', ');
}

export function TemplateEditor({ template, taken, onEdited, saving, failure, onSave, onCancel }: TemplateEditorProps) {
  const [topic, setTopic] = useState(template?.topic ?? '');
  const [subject, setSubject] = useState(template?.subject ?? '');
  const [body, setBody] = useState(template?.body ?? '');

  const [asking, setAsking] = useState(false);
  const known = valuesIn(`${template?.subject ?? ''} ${template?.body ?? ''}`);
  const added = template === null ? [] : [...valuesIn(`${subject} ${body}`)].filter((name) => !known.has(name));
  const exists = template === null && taken.includes(topic.trim());

  function send() {
    setAsking(false);
    onSave({ topic: topic.trim(), subject, body });
  }

  function edited(next: TemplateDraft) {
    onEdited(
      next.topic !== (template?.topic ?? '') ||
        next.subject !== (template?.subject ?? '') ||
        next.body !== (template?.body ?? ''),
    );
  }

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (added.length > 0) {
      setAsking(true);
    } else {
      send();
    }
  }

  return (
    <>
      <form aria-label="Template" onSubmit={submit} className="flex flex-col gap-5">
        <Field
          label="Topic"
          hint="The feature and the event, such as grading.released."
          error={exists ? `${topicName(topic.trim())} already has a message. Choose Edit in the list to change it.` : undefined}
        >
          {(control) => (
            <TextInput
              {...control}
              required
              readOnly={template !== null}
              value={topic}
              onChange={(event) => {
                setTopic(event.target.value);
                edited({ topic: event.target.value, subject, body });
              }}
            />
          )}
        </Field>
        <Field label="Subject">
          {(control) => (
            <TextInput
              {...control}
              required
              maxLength={200}
              value={subject}
              onChange={(event) => {
                setSubject(event.target.value);
                edited({ topic, subject: event.target.value, body });
              }}
            />
          )}
        </Field>
        <Field
          label="Message"
          hint={
            known.size === 0
              ? 'Write {{name}} where a value belongs, such as {{lab}} or {{score}}.'
              : `Values filled in for each person: ${written(known)}.`
          }
        >
          {(control) => (
            <TextArea
              {...control}
              required
              rows={8}
              maxLength={4000}
              value={body}
              onChange={(event) => {
                setBody(event.target.value);
                edited({ topic, subject, body: event.target.value });
              }}
            />
          )}
        </Field>
        {failure === undefined ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {failure}
          </p>
        )}
        <div className="flex flex-wrap-reverse justify-end gap-2">
          {template === null ? null : <Button onClick={onCancel}>New template instead</Button>}
          <Button type="submit" variant="primary" disabled={saving || exists}>
            {saving ? 'Saving' : 'Save template'}
          </Button>
        </div>
      </form>
      {asking ? (
        <ConfirmDialog
          title={`Use ${written(added)}?`}
          detail="The saved message does not use this value. If the event does not supply it, nobody receives the message, by email, in Teams or under My messages."
          confirm="Save anyway"
          dismiss="Keep editing"
          danger
          onConfirm={send}
          onClose={() => {
            setAsking(false);
          }}
        />
      ) : null}
    </>
  );
}
