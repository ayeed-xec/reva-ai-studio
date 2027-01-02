import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Button } from "../../ui/Button";
import { Field, TextInput } from "../../ui/Field";
import { Panel } from "../../ui/Panel";
import { Segmented } from "../../ui/Segmented";
import { useToasts } from "../../ui/toasts";
import {
  formatMoment,
  saveSignIn,
  signInQuery,
  type SignInMode,
  type SignInSettingsView,
} from "./api";

const modes = [
  { value: "local", label: "Studio passwords" },
  { value: "entra", label: "Microsoft Entra" },
] as const satisfies readonly { value: SignInMode; label: string }[];

interface Draft {
  mode: SignInMode;
  tenant_id: string;
  issuer: string;
  client_id: string;
  client_secret: string;
  access_contact: string;
}

function draftOf(view: SignInSettingsView): Draft {
  const start = view.draft ?? view.file;
  return {
    mode: start?.mode ?? "local",
    tenant_id: "",
    issuer: start?.issuer ?? "",
    client_id: start?.client_id ?? "",
    client_secret: "",
    access_contact: start?.access_contact ?? "",
  };
}

function secretHint(view: SignInSettingsView): string {
  const stamp = view.draft?.client_secret ?? null;
  if (stamp === null) {
    return "Paste the secret value from Certificates & secrets. It is stored encrypted and never shown again.";
  }
  return `Set on ${formatMoment(stamp.set_at)} by ${stamp.set_by}. Leave empty to keep it.`;
}

export function SignInForm({ view }: { view: SignInSettingsView }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [draft, setDraft] = useState(() => draftOf(view));
  const save = useMutation({
    mutationFn: () =>
      saveSignIn({
        mode: draft.mode,
        tenant_id: draft.tenant_id,
        issuer: draft.issuer,
        client_id: draft.client_id,
        client_secret: draft.client_secret === "" ? null : draft.client_secret,
        access_contact: draft.access_contact,
      }),
    onSuccess: (saved) => {
      queryClient.setQueryData(signInQuery.queryKey, saved);
      showToast("Draft saved. Nobody is affected until you turn it on.", "ok");
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  function text(
    key: Exclude<keyof Draft, "mode">,
    label: string,
    hint: string,
    extra: { type?: string } = {},
  ) {
    return (
      <Field label={label} hint={hint}>
        {(control) => (
          <TextInput
            {...control}
            {...extra}
            maxLength={200}
            autoComplete="off"
            value={draft[key]}
            onChange={(event) => {
              setDraft({ ...draft, [key]: event.target.value });
            }}
          />
        )}
      </Field>
    );
  }

  return (
    <Panel title="Step 1. Choose the settings">
      <form
        aria-label="Sign-in settings"
        onSubmit={submit}
        className="flex flex-col gap-5"
      >
        <div className="flex">
        <Segmented
          label="How people sign in"
          options={modes}
          value={draft.mode}
          onChange={(mode) => {
            setDraft({ ...draft, mode });
          }}
        />
        </div>
        {draft.mode === "local" ? (
          <p className="text-sm text-muted">
            People sign in with a username and password that an administrator
            gives them in the studio.
          </p>
        ) : (
          <>
            <p className="text-sm text-muted">
              New people get the role of their Microsoft group, or the role
              for people in no mapped group; both are set further down this
              page.
            </p>
            <div className="grid gap-x-8 gap-y-5 md:grid-cols-2">
              {text(
                "tenant_id",
                "Directory (tenant) ID",
                "From the app registration overview. Leave empty if you enter the issuer instead.",
              )}
              {text(
                "issuer",
                "Issuer",
                "Filled in from the tenant ID when you save. Only change it if IT gave you another one.",
              )}
              {text(
                "client_id",
                "Application (client) ID",
                "From the app registration overview.",
              )}
              {text("client_secret", "Client secret", secretHint(view), {
                type: "password",
              })}
              {text(
                "access_contact",
                "Who gives people access",
                "Shown to someone whose account is not allowed in, for example an email address.",
              )}
              <Field
                label="Redirect URI"
                hint="Add this as a Web redirect URI in the app registration."
              >
                {(control) => (
                  <TextInput {...control} readOnly value={view.redirect_uri} />
                )}
              </Field>
            </div>
          </>
        )}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <p className="text-sm text-muted">
            {view.draft === null
              ? "Nothing is saved yet."
              : `Draft saved by ${view.draft.saved.saved_by} on ${formatMoment(view.draft.saved.saved_at)}.`}
          </p>
          <Button
            type="submit"
            variant={view.draft === null ? "primary" : "secondary"}
            disabled={save.isPending}>
            {save.isPending ? "Saving the draft" : "Save draft"}
          </Button>
        </div>
        {save.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {save.error.message}
          </p>
        )}
      </form>
    </Panel>
  );
}
