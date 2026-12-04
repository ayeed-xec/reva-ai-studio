import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState, type FormEvent } from "react";
import { Button } from "../../ui/Button";
import { Field, TextInput } from "../../ui/Field";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { useToasts } from "../../ui/toasts";
import {
  checkConnection,
  connectionsQuery,
  formatMoment,
  originLabels,
  saveConnection,
  type ConnectionCard as Card,
  type ConnectionName,
} from "./api";

interface Copy {
  title: string;
  address: string;
  addressHint: string;
  token: string;
}

const copy: Record<ConnectionName, Copy> = {
  cluster: {
    title: "Cluster",
    address: "Rancher address",
    addressHint: "The Rancher server, such as https://rancher.example.edu.",
    token: "Rancher API token",
  },
  student_router: {
    title: "Class model router",
    address: "Router address",
    addressHint: "The router that serves class models, ending in /v1.",
    token: "Router API key",
  },
  researcher_router: {
    title: "Researcher model router",
    address: "Router address",
    addressHint:
      "The router that serves researcher models, ending in /v1. Needs the class model router too.",
    token: "Router API key",
  },
  prometheus: {
    title: "Prometheus",
    address: "Prometheus address",
    addressHint: "Where GPU and service metrics are read from.",
    token: "Prometheus token",
  },
  alertmanager: {
    title: "Alertmanager",
    address: "Alert service",
    addressHint:
      "Inside the cluster, written as namespace/service:port. Reached through the cluster connection.",
    token: "",
  },
  hugging_face: {
    title: "Hugging Face",
    address: "Hugging Face address",
    addressHint:
      "https://huggingface.co. The token lets the cluster download gated models; it is used at once, with no restart.",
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
    return "Read from a file named in studio.toml. Paste a token here to replace it.";
  }
  return "Not set yet. It is stored encrypted and never shown again.";
}

export function ConnectionCard({ card }: { card: Card }) {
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
      showToast(
        `${words.title} saved. It is used after the next restart.`,
        "ok",
      );
      return queryClient.invalidateQueries({
        queryKey: connectionsQuery.queryKey,
      });
    },
  });
  const check = useMutation({
    mutationFn: () => checkConnection(card.connection),
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    check.reset();
    save.mutate();
  }

  return (
    <Panel
      title={words.title}
      actions={
        <Pill tone={card.address_from === "missing" ? "warn" : "info"}>
          {originLabels[card.address_from]}
        </Pill>
      }
    >
      <form
        aria-label={`${words.title} connection`}
        onSubmit={submit}
        className="flex flex-col gap-3"
      >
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
        {card.waiting_for_restart ? (
          <p className="text-sm text-warn">
            Saved, and used after the next restart.
          </p>
        ) : null}
        <div className="flex flex-wrap gap-2">
          <Button type="submit" variant="primary" disabled={save.isPending}>
            {save.isPending ? "Saving" : "Save"}
          </Button>
          <Button
            disabled={check.isPending || card.address_from === "missing"}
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
    </Panel>
  );
}
