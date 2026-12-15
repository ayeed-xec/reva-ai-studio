import { useMutation } from "@tanstack/react-query";
import { Button } from "../../ui/Button";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { useToasts } from "../../ui/toasts";
import { sendTest, type NotificationPreferences } from "./api";

function teamsText(channels: readonly string[]) {
  if (channels.length === 0) {
    return "Not set up on this server.";
  }
  return channels.length === 1
    ? `1 channel set up: ${channels.join("")}.`
    : `${String(channels.length)} channels set up: ${channels.join(", ")}.`;
}

export function DeliveryCard({ saved }: { saved: NotificationPreferences }) {
  const showToast = useToasts((state) => state.show);
  const test = useMutation({
    mutationFn: sendTest,
    onSuccess: (sent) => {
      showToast(
        sent.channel === "teams"
          ? "Test sent to your Teams channel. It should appear within a minute."
          : "Test sent to your email address. It should arrive within a minute.",
        "ok",
      );
    },
    onError: (error) => {
      showToast(error.message, "err");
    },
  });
  return (
    <Panel title="Delivery">
      <dl className="grid grid-cols-[auto_1fr] items-center gap-x-4 gap-y-2 text-sm">
        <dt className="font-medium text-ink">Email</dt>
        <dd className="flex flex-wrap items-center gap-2">
          {saved.email_ready ? (
            <Pill tone="ok">Working</Pill>
          ) : (
            <>
              <Pill tone="warn">Not set up</Pill>
              <span className="text-muted">
                Email is not set up on this server (ask IT to set it up).
              </span>
            </>
          )}
        </dd>
        <dt className="font-medium text-ink">Teams</dt>
        <dd className="flex flex-wrap items-center gap-2">
          <Pill tone={saved.teams_channels.length > 0 ? "ok" : "neutral"}>
            {saved.teams_channels.length > 0 ? "Working" : "Off"}
          </Pill>
          <span className="text-muted">{teamsText(saved.teams_channels)}</span>
        </dd>
      </dl>
      <div className="mt-3">
        <Button
          disabled={test.isPending || saved.channel === "muted"}
          onClick={() => {
            test.mutate();
          }}
        >
          {test.isPending ? "Sending…" : "Send me a test"}
        </Button>
        {saved.channel === "muted" ? (
          <p className="mt-1 text-xs text-muted">
            Choose email or Teams and save to send a test.
          </p>
        ) : null}
      </div>
    </Panel>
  );
}
