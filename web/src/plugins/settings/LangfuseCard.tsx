import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState, type FormEvent } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { Field, TextInput } from "../../ui/Field";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { useToasts } from "../../ui/toasts";
import {
  checkLangfuse,
  formatMoment,
  langfuseQuery,
  originLabels,
  saveLangfuse,
  type LangfuseView,
} from "./api";

function secretHint(view: LangfuseView): string {
  const secret = view.secret_key;
  if (secret.set !== null) {
    return `Set on ${formatMoment(secret.set.set_at)} by ${secret.set.set_by}. Leave empty to keep it.`;
  }
  if (secret.from === "file") {
    return "Read from a file named in the server configuration file (ask IT to change it). Paste a key here to replace it.";
  }
  return "Starts with sk-lf-. It is stored encrypted and never shown again.";
}

function Toggle({
  label,
  hint,
  checked,
  onChange,
}: {
  label: string;
  hint: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  const id = useId();
  return (
    <div className="flex flex-col gap-1">
      <label
        htmlFor={id}
        className="flex items-center gap-2 text-sm font-semibold text-ink"
      >
        <input
          id={id}
          type="checkbox"
          aria-describedby={`${id}-hint`}
          checked={checked}
          onChange={(event) => {
            onChange(event.target.checked);
          }}
        />
        {label}
      </label>
      <p id={`${id}-hint`} className="text-xs text-muted">
        {hint}
      </p>
    </div>
  );
}

function LangfuseForm({ view }: { view: LangfuseView }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [enabled, setEnabled] = useState(view.enabled);
  const [host, setHost] = useState(view.host ?? "");
  const [publicKey, setPublicKey] = useState(view.public_key ?? "");
  const [secretKey, setSecretKey] = useState("");
  const [sampleRate, setSampleRate] = useState(String(view.sample_rate));
  const [captureContent, setCaptureContent] = useState(view.capture_content);
  const save = useMutation({
    mutationFn: () =>
      saveLangfuse({
        enabled,
        host,
        public_key: publicKey,
        secret_key: secretKey === "" ? null : secretKey,
        sample_rate: Number(sampleRate),
        capture_content: captureContent,
      }),
    onSuccess: (saved) => {
      setSecretKey("");
      showToast("Langfuse saved. It applies at once.", "ok");
      queryClient.setQueryData(langfuseQuery.queryKey, saved);
    },
  });
  const check = useMutation({ mutationFn: checkLangfuse });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    check.reset();
    save.mutate();
  }

  return (
    <form
      aria-label="Langfuse connection"
      onSubmit={submit}
      className="flex flex-col gap-3"
    >
      <Toggle
        label="Send model-call traces to Langfuse"
        hint="One trace for each chat turn and gateway request. Turning this off stops sending at once."
        checked={enabled}
        onChange={setEnabled}
      />
      <Field
        label="Langfuse address"
        hint="The campus Langfuse, such as https://langfuse.gpu.reva.edu.in."
      >
        {(control) => (
          <TextInput
            {...control}
            required
            maxLength={300}
            autoComplete="off"
            value={host}
            onChange={(event) => {
              setHost(event.target.value);
            }}
          />
        )}
      </Field>
      <Field
        label="Public key"
        hint="The project's public key, starting with pk-lf-."
      >
        {(control) => (
          <TextInput
            {...control}
            required
            maxLength={200}
            autoComplete="off"
            value={publicKey}
            onChange={(event) => {
              setPublicKey(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="Secret key" hint={secretHint(view)}>
        {(control) => (
          <TextInput
            {...control}
            type="password"
            autoComplete="off"
            value={secretKey}
            onChange={(event) => {
              setSecretKey(event.target.value);
            }}
          />
        )}
      </Field>
      <Field
        label="Share of calls to send"
        hint="From 0 to 1. 1 sends every call; 0.25 sends one in four."
      >
        {(control) => (
          <TextInput
            {...control}
            required
            type="number"
            min={0}
            max={1}
            step={0.05}
            value={sampleRate}
            onChange={(event) => {
              setSampleRate(event.target.value);
            }}
          />
        )}
      </Field>
      <Toggle
        label="Keep prompt and answer text"
        hint="Off sends only who asked, the model, tokens and timings, never what was written."
        checked={captureContent}
        onChange={setCaptureContent}
      />
      <p className="text-sm text-muted">
        {view.dropped === 0
          ? "No traces dropped since the studio started."
          : `${String(view.dropped)} traces dropped since the studio started, because Langfuse was slow or unreachable. Chat was not affected.`}
      </p>
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={save.isPending}>
          {save.isPending ? "Saving" : "Save"}
        </Button>
        <Button
          disabled={check.isPending || view.from === "missing"}
          onClick={() => {
            check.mutate();
          }}
        >
          {check.isPending ? "Checking" : "Check connection"}
        </Button>
      </div>
      {check.data === undefined ? null : (
        <p
          role="status"
          className={`text-sm font-medium ${check.data.connected ? "text-ok" : "text-err"}`}
        >
          {check.data.message}
        </p>
      )}
      {[save.error, check.error].map((error) =>
        error === null ? null : (
          <p
            key={error.message}
            role="alert"
            className="text-sm font-medium text-err"
          >
            {error.message}
          </p>
        ),
      )}
    </form>
  );
}

export function LangfuseCard() {
  const view = useQuery(langfuseQuery);
  return (
    <Panel
      title="Langfuse"
      actions={
        view.data === undefined ? null : (
          <Pill tone={view.data.from === "missing" ? "warn" : "info"}>
            {originLabels[view.data.from]}
          </Pill>
        )
      }
    >
      <QueryStatus
        query={view}
        loading="Loading the Langfuse settings"
        failure="The Langfuse settings could not be loaded"
      >
        {(loaded) => (
          <LangfuseForm key={loaded.saved?.saved_at ?? "file"} view={loaded} />
        )}
      </QueryStatus>
    </Panel>
  );
}
