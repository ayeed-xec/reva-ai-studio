import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useId, useState, type FormEvent } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Field, TextInput } from "../../ui/Field";
import { useToasts } from "../../ui/toasts";
import {
  formatMoment,
  langfuseQuery,
  originNote,
  saveLangfuse,
  type LangfuseView,
} from "./api";
import { ConnectionActions } from "./ConnectionActions";
import { ConnectionRow } from "./ConnectionRow";
import { problemOf, type CheckState } from "./useConnectionChecks";
import { useUnsaved } from "../../shell/unsaved";

function secretHint(view: LangfuseView): string {
  const secret = view.secret_key;
  if (secret.set !== null) {
    return `Set on ${formatMoment(secret.set.set_at)} by ${secret.set.set_by}. Leave empty to keep it.`;
  }
  if (secret.from === "file") {
    return "Read from a file named in the server configuration file. Paste a key here to replace it.";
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
        className="flex items-center gap-2 text-sm font-medium text-ink"
      >
        <input
          className="size-4 accent-action"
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

interface LangfuseCardProps {
  check: CheckState;
  onCheck: () => void;
  onSaved: () => void;
}

function LangfuseForm({ view, check, onCheck, onSaved }: LangfuseCardProps & { view: LangfuseView }) {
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
      onSaved();
      showToast("Langfuse saved. It applies at once.", "ok");
      queryClient.setQueryData(langfuseQuery.queryKey, saved);
    },
  });
  const edited =
    enabled !== view.enabled ||
    host !== (view.host ?? "") ||
    publicKey !== (view.public_key ?? "") ||
    secretKey !== "" ||
    Number(sampleRate) !== view.sample_rate ||
    captureContent !== view.capture_content;
  useUnsaved(edited);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  return (
    <form
      aria-label="Langfuse connection"
      onSubmit={submit}
      className="flex flex-col gap-6"
    >
      <Toggle
        label="Send model-call traces to Langfuse"
        hint="One trace for each chat turn and gateway request. Turning this off stops sending at once."
        checked={enabled}
        onChange={setEnabled}
      />
      <div className="grid gap-x-8 gap-y-5 md:grid-cols-2">
      <Field
        label="Langfuse address"
        hint="Such as https://langfuse.gpu.reva.edu.in."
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
        hint="Starts with pk-lf-."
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
      </div>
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
      <ConnectionActions
        note={originNote(view.from, view.saved)}
        edited={edited}
        saving={save.isPending}
        canCheck={view.from !== "missing"}
        onCheck={onCheck}
        check={check}
        failure={save.error}
      />
    </form>
  );
}

function statusOf(view: LangfuseView | undefined, check: CheckState) {
  if (view === undefined) {
    return null;
  }
  if (view.from === "missing") {
    return { label: "Not set", tone: "neutral" } as const;
  }
  if (problemOf(check) !== null) {
    return { label: "Problem", tone: "err" } as const;
  }
  return view.enabled
    ? ({ label: "On", tone: "ok" } as const)
    : ({ label: "Off", tone: "neutral" } as const);
}

export function LangfuseCard(props: LangfuseCardProps) {
  const view = useQuery(langfuseQuery);
  return (
    <ConnectionRow
      title="Langfuse"
      purpose="Receives a trace of each call to an AI model."
      status={statusOf(view.data, props.check)}
      problem={problemOf(props.check)}
    >
      <QueryStatus
        query={view}
        loading="Loading the Langfuse settings"
        failure="The Langfuse settings could not be loaded"
      >
        {(loaded) => (
          <LangfuseForm key={loaded.saved?.saved_at ?? "file"} view={loaded} {...props} />
        )}
      </QueryStatus>
    </ConnectionRow>
  );
}
