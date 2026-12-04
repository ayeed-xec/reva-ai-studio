import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { StudioApiError } from "../../api/client";
import { useState, type FormEvent } from "react";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button, ButtonLink } from "../../ui/Button";
import { Dialog } from "../../ui/Dialog";
import { Field, TextArea } from "../../ui/Field";
import { Table } from "../../ui/Table";
import { useToasts } from "../../ui/toasts";
import {
  approveModel,
  declineModel,
  modelRequestsKey,
  modelRequestsQuery,
  servingLink,
  unpublishModel,
  type ModelReview,
} from "./api";

const GIB = 1024 ** 3;

const stateText: Record<ModelReview["state"], string> = {
  waiting: "Waiting for you",
  copying: "Copying the files",
  approved: "Copied, turn it on",
  published: "Shared",
  declined: "Declined",
  withdrawn: "Withdrawn",
  unpublished: "Taken down",
};

interface Closing {
  request: ModelReview;
  kind: "decline" | "unpublish";
}

function NoteDialog({
  closing,
  onClose,
}: {
  closing: Closing;
  onClose: () => void;
}) {
  const [note, setNote] = useState("");
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const { request, kind } = closing;
  const close = useMutation({
    mutationFn: () =>
      kind === "decline"
        ? declineModel(request.id, note)
        : unpublishModel(request.id, note),
    onSuccess: async () => {
      show(
        kind === "decline"
          ? `Declined ${request.person}'s model.`
          : `${request.served_name} is no longer shared.`,
        "ok",
      );
      await queryClient.invalidateQueries({ queryKey: modelRequestsKey });
      onClose();
    },
    onError: (error) => {
      show(error.message, "err");
    },
  });
  return (
    <Dialog
      title={
        kind === "decline"
          ? `Decline ${request.name}?`
          : `Stop sharing ${request.served_name}?`
      }
      onClose={onClose}
    >
      <form
        className="flex flex-col gap-3"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          close.mutate();
        }}
      >
        <p className="text-sm text-muted">
          {kind === "decline"
            ? `${request.person} reads this note with the decision.`
            : `Nobody can call it from now on. Remove its engine in the cluster console to free the GPU. ${request.person} reads this note.`}
        </p>
        <Field label="Note">
          {(control) => (
            <TextArea
              {...control}
              required
              rows={3}
              value={note}
              onChange={(event) => {
                setNote(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex justify-end gap-2">
          <Button onClick={onClose}>Cancel</Button>
          <Button
            type="submit"
            variant="primary"
            disabled={close.isPending || note.trim() === ""}
          >
            {kind === "decline" ? "Decline" : "Stop sharing"}
          </Button>
        </div>
      </form>
    </Dialog>
  );
}

function Card({ request }: { request: ModelReview }) {
  return (
    <div className="flex max-w-md flex-col gap-1 text-sm">
      <span className="font-medium text-ink">{`${request.name} (${request.served_name})`}</span>
      <span className="text-muted">
        {`${request.repository ?? "Uploaded"} · ${(request.bytes / GIB).toFixed(1)} GB · needs about ${String(request.gpu_gib ?? 0)} GB of GPU memory`}
      </span>
      <span>{`Source: ${request.source}`}</span>
      <span>{`Licence: ${request.licence}`}</span>
      <span>{`Why: ${request.reason}`}</span>
      {request.embedding ? (
        <span>
          Embedding model: it turns text into vectors for search, not chat.
        </span>
      ) : null}
      {request.gpu_gib !== null &&
      request.tier_gpu_gib !== null &&
      request.gpu_gib > request.tier_gpu_gib ? (
        <span className="text-err">{`Too big for the ${request.tier} tier: an engine there has ${String(request.tier_gpu_gib)} GB of GPU memory.`}</span>
      ) : null}
      {request.problem === null ? null : (
        <span className="text-err">{request.problem}</span>
      )}
    </div>
  );
}

function Actions({
  request,
  approving,
  onApprove,
  onClose,
}: {
  request: ModelReview;
  approving: boolean;
  onApprove: () => void;
  onClose: (kind: Closing["kind"]) => void;
}) {
  const link = servingLink(request);
  return (
    <div className="flex flex-wrap gap-2">
      {request.state === "waiting" ? (
        <>
          <Button
            variant="primary"
            disabled={approving}
            aria-label={`Approve ${request.name}`}
            onClick={onApprove}
          >
            Approve
          </Button>
          <Button
            aria-label={`Decline ${request.name}`}
            onClick={() => {
              onClose("decline");
            }}
          >
            Decline
          </Button>
        </>
      ) : null}
      {request.state === "approved" && link !== null ? (
        <ButtonLink variant="primary" to={link}>
          Turn it on in the cluster console
        </ButtonLink>
      ) : null}
      {request.state === "approved" || request.state === "published" ? (
        <Button
          aria-label={`Stop sharing ${request.name}`}
          onClick={() => {
            onClose("unpublish");
          }}
        >
          Stop sharing
        </Button>
      ) : null}
    </div>
  );
}

export function ModelRequests() {
  const requests = useQuery(modelRequestsQuery);
  const [closing, setClosing] = useState<Closing | null>(null);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const approve = useMutation({
    mutationFn: (request: ModelReview) => approveModel(request.id),
    onSuccess: async (_, request) => {
      show(`Copying ${request.name} to the shared models folder.`, "ok");
      await queryClient.invalidateQueries({ queryKey: modelRequestsKey });
    },
    onError: (error) => {
      show(error.message, "err");
    },
  });

  if (
    requests.error instanceof StudioApiError &&
    requests.error.status === 404
  ) {
    return null;
  }

  return (
    <section aria-labelledby="model-requests" className="grid gap-3">
      <div>
        <h2 id="model-requests" className="text-base font-semibold text-ink">
          Researchers&apos; own models
        </h2>
        <p className="text-sm text-muted">
          Researchers ask to share a model they added. Approving copies it to
          the shared models folder; you then turn it on in the cluster console,
          where the change is drafted, approved and applied as usual.
        </p>
      </div>
      <QueryStatus
        query={requests}
        loading="Loading the requests"
        failure="The requests could not be loaded"
      >
        {(list) =>
          list.length === 0 ? (
            <p className="text-sm text-muted">No model requests are waiting.</p>
          ) : (
            <Table
              caption="Requests to share researchers' own models"
              rows={list}
              rowKey={(request) => request.id}
              columns={[
                { header: "Person", cell: (request) => request.person },
                {
                  header: "Model",
                  cell: (request) => <Card request={request} />,
                },
                {
                  header: "For",
                  cell: (request) =>
                    request.audience === "everyone"
                      ? "Researchers and students"
                      : "Researchers",
                },
                {
                  header: "State",
                  cell: (request) => stateText[request.state],
                },
                {
                  header: "Decision",
                  cell: (request) => (
                    <Actions
                      request={request}
                      approving={approve.isPending}
                      onApprove={() => {
                        approve.mutate(request);
                      }}
                      onClose={(kind) => {
                        setClosing({ request, kind });
                      }}
                    />
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
      {closing === null ? null : (
        <NoteDialog
          closing={closing}
          onClose={() => {
            setClosing(null);
          }}
        />
      )}
    </section>
  );
}
