import { useState, type FormEvent } from "react";
import { Button } from "../../ui/Button";
import { Field, TextArea, TextInput } from "../../ui/Field";
import type { NotificationTemplate, TemplateDraft } from "./api";

interface TemplateEditorProps {
  template: NotificationTemplate | null;
  saving: boolean;
  failure: string | undefined;
  onSave: (draft: TemplateDraft) => void;
  onCancel: () => void;
}

export function TemplateEditor({
  template,
  saving,
  failure,
  onSave,
  onCancel,
}: TemplateEditorProps) {
  const [topic, setTopic] = useState(template?.topic ?? "");
  const [subject, setSubject] = useState(template?.subject ?? "");
  const [body, setBody] = useState(template?.body ?? "");

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSave({ topic: topic.trim(), subject, body });
  }

  return (
    <form
      aria-label="Template"
      onSubmit={submit}
      className="flex max-w-2xl flex-col gap-4"
    >
      <Field
        label="Topic"
        hint="The plugin id and the event, as the plugin that sends it names them, such as grading.released."
      >
        {(control) => (
          <TextInput
            {...control}
            required
            readOnly={template !== null}
            value={topic}
            onChange={(event) => {
              setTopic(event.target.value);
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
            }}
          />
        )}
      </Field>
      <Field
        label="Message"
        hint="Write {{name}} where a value from the request belongs, such as {{lab}} or {{score}}."
      >
        {(control) => (
          <TextArea
            {...control}
            required
            rows={6}
            maxLength={4000}
            value={body}
            onChange={(event) => {
              setBody(event.target.value);
            }}
          />
        )}
      </Field>
      {failure === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" variant="primary" disabled={saving}>
          {saving ? "Saving" : "Save template"}
        </Button>
        {template === null ? null : (
          <Button onClick={onCancel}>Write a new template instead</Button>
        )}
      </div>
    </form>
  );
}
