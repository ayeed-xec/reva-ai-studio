import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Field, TextInput } from "../../ui/Field";
import { useToasts } from "../../ui/toasts";
import {
  connectionsQuery,
  formatMoment,
  originNote,
  saveConnection,
  type ConnectionCard as Card,
  type ConnectionName,
} from "./api";
import { ConnectionActions } from "./ConnectionActions";
import { ConnectionRow } from "./ConnectionRow";
import { problemOf, type CheckState } from "./useConnectionChecks";
import { useUnsaved } from "../../shell/unsaved";

interface Copy {
  title: string;
  purpose: string;
  address: string;
  addressHint: string;
  token: string;
}

const copy: Record<ConnectionName, Copy> = {
  cluster: {
    title: "Cluster",
    purpose: "Runs notebooks and GPU work.",
    address: "Rancher address",
    addressHint: "Such as https://rancher.example.edu.",
    token: "Rancher API token",
  },
  student_router: {
    title: "Class model router",
    purpose: "Serves the models used in classes.",
    address: "Router address",
    addressHint: "Ends in /v1.",
    token: "Router API key",
  },
  researcher_router: {
    title: "Researcher model router",
    purpose: "Serves the models used in research.",
    address: "Router address",
    addressHint:
      "Ends in /v1. Needs the class model router too.",
    token: "Router API key",
  },
  prometheus: {
    title: "Prometheus",
    purpose: "Supplies GPU and service metrics.",
    address: "Prometheus address",
    addressHint: "Such as https://prometheus.example.edu.",
    token: "Prometheus token",
  },
  alertmanager: {
    title: "Alertmanager",
    purpose: "Supplies the alerts administrators see.",
    address: "Alert service",
    addressHint:
      "Inside the cluster, written as namespace/service:port. Reached through the cluster connection.",
    token: "",
  },
  hugging_face: {
    title: "Hugging Face",
    purpose: "Lets the cluster download gated models.",
    address: "Hugging Face address",
    addressHint:
      "Usually https://huggingface.co.",
    token: "Hugging Face access token (read only)",
  },
};

function tokenHint(card: Card): string {
  const token = card.token;
  if (token === null) {
    return "";
  }
  if (token.set !== null) {
    return `Set on ${formatMoment(token.set.set_at)} by ${token.set.set_by}. Leave empty to keep it.`;
  }
  if (token.from === "file") {
    return "Read from a file named in the server configuration file. Paste a token here to replace it.";
  }
  return "Stored encrypted and never shown again.";
}

interface ConnectionCardProps {
  card: Card;
  check: CheckState;
  onCheck: () => void;
  onSaved: () => void;
}

function ConnectionForm({ card, check, onCheck, onSaved }: ConnectionCardProps) {
  const words = copy[card.connection];
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [address, setAddress] = useState(card.address ?? "");
  const [token, setToken] = useState("");
  const save = useMutation({
    mutationFn: () =>
      saveConnection(card.connection, {
        address,
        token: token === "" ? null : token,
      }),
    onSuccess: () => {
      setToken("");
      onSaved();
      showToast(
        `${words.title} saved and in use.`,
        "ok",
      );
      return queryClient.invalidateQueries({
        queryKey: connectionsQuery.queryKey,
      });
    },
  });
  const edited = address !== (card.address ?? "") || token !== "";
  useUnsaved(edited);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  return (
    <form
      aria-label={`${words.title} connection`}
      onSubmit={submit}
      className="flex flex-col gap-6"
    >
      <div className="grid gap-x-8 gap-y-5 md:grid-cols-2">
        <Field label={words.address} hint={words.addressHint}>
          {(control) => (
            <TextInput
              {...control}
              required
              maxLength={300}
              autoComplete="off"
              value={address}
              onChange={(event) => {
                setAddress(event.target.value);
              }}
            />
          )}
        </Field>
        {card.token === null ? null : (
          <Field label={words.token} hint={tokenHint(card)}>
            {(control) => (
              <TextInput
                {...control}
                type="password"
                autoComplete="off"
                value={token}
                onChange={(event) => {
                  setToken(event.target.value);
                }}
              />
            )}
          </Field>
        )}
      </div>
      <p className="text-sm text-muted">
        Saving tests the new values first. If the test fails, nothing changes.
      </p>
      <ConnectionActions
        note={originNote(card.address_from, card.saved)}
        edited={edited}
        saving={save.isPending}
        canCheck={card.address_from !== "missing"}
        onCheck={onCheck}
        check={check}
        failure={save.error}
      />
    </form>
  );
}

function statusOf(card: Card, check: CheckState) {
  if (card.address_from === "missing") {
    return { label: "Not set", tone: "neutral" } as const;
  }
  if (problemOf(check) !== null) {
    return { label: "Problem", tone: "err" } as const;
  }
  return check.result === undefined
    ? ({ label: "Set", tone: "neutral" } as const)
    : ({ label: "Connected", tone: "ok" } as const);
}

export function ConnectionCard(props: ConnectionCardProps) {
  const { card, check } = props;
  const words = copy[card.connection];
  return (
    <ConnectionRow
      title={words.title}
      purpose={words.purpose}
      status={statusOf(card, check)}
      problem={problemOf(check)}
    >
      <ConnectionForm key={card.saved?.saved_at ?? "file"} {...props} />
    </ConnectionRow>
  );
}
