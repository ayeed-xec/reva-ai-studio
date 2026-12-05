import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { StudioApiError } from "../../api/client";
import { QueryStatus } from "../../shell/QueryStatus";
import { Button } from "../../ui/Button";
import { Panel } from "../../ui/Panel";
import { Pill } from "../../ui/Pill";
import { useToasts } from "../../ui/toasts";
import { WarningLine } from "../../ui/WarningLine";
import { acknowledgeAlert, alertBoardQuery, type AlertBoard, type AlertCard } from "./api";
import type { components } from "../../api/schema";
import { celsius, clockTime, seconds } from "./format";

const rules: Record<AlertCard["rule"], { title: string; unit: (value: number) => string }> = {
  gpu_temperature: { title: "GPU temperature", unit: celsius },
  first_token_latency: { title: "Time to first token, p95", unit: seconds },
};

function alertName(alert: AlertCard) {
  return `${rules[alert.rule].title} on ${alert.subject}`;
}

type ClusterAlert = components["schemas"]["ClusterAlertCard"];

export function warningsOf(board: AlertBoard): string[] {
  return [
    ...board.alerts.filter((alert) => alert.acknowledged_at === null).map(alertName),
    ...board.cluster.map(clusterAlertName),
  ];
}

function clusterAlertName(alert: ClusterAlert) {
  return alert.summary ?? alert.name;
}

function severityTone(severity: string | null) {
  return severity === "critical" ? "err" : severity === "warning" ? "warn" : "info";
}

function ClusterAlertRow({ alert }: { alert: ClusterAlert }) {
  return (
    <li className="flex flex-col gap-1 border-b border-line px-4 py-3 last:border-b-0">
      <div className="flex flex-wrap items-center gap-2">
        <h3 className="text-sm font-semibold text-ink">{clusterAlertName(alert)}</h3>
        <Pill tone={severityTone(alert.severity)}>{alert.severity === null ? "Firing" : `Firing · ${alert.severity}`}</Pill>
      </div>
      <p className="text-xs text-muted">
        Cluster rule {alert.name}
        {alert.since === null ? "" : `, firing since ${clockTime(alert.since)}`}
      </p>
    </li>
  );
}

function lastChecked(checkedAt: string | null) {
  return checkedAt === null
    ? "The alert rules have not been checked yet. The first check runs within a minute."
    : `Rules last checked at ${clockTime(checkedAt)}.`;
}

interface AlertRowProps {
  alert: AlertCard;
  acknowledging: boolean;
  onAcknowledge: (alert: AlertCard) => void;
}

function AlertRow({ alert, acknowledging, onAcknowledge }: AlertRowProps) {
  const { unit } = rules[alert.rule];
  const acknowledged = alert.acknowledged_at !== null;
  return (
    <li className="flex flex-wrap items-start justify-between gap-3 border-b border-line px-4 py-3 last:border-b-0">
      <div className="flex flex-col gap-1">
        <div className="flex flex-wrap items-center gap-2">
          <h3 className="text-sm font-semibold text-ink">{alertName(alert)}</h3>
          <Pill tone={acknowledged ? "info" : "err"}>{acknowledged ? "Acknowledged" : "Firing"}</Pill>
        </div>
        <p className="text-sm text-text">
          {unit(alert.latest_value)} now, peak {unit(alert.peak_value)}, limit {unit(alert.threshold)}.
        </p>
        <p className="text-xs text-muted">
          Firing since {clockTime(alert.fired_at)}
          {alert.acknowledged_at === null ? "" : `, acknowledged at ${clockTime(alert.acknowledged_at)}`}
        </p>
      </div>
      {acknowledged ? null : (
        <Button
          aria-label={`Acknowledge ${alertName(alert)}`}
          disabled={acknowledging}
          onClick={() => {
            onAcknowledge(alert);
          }}
        >
          Acknowledge
        </Button>
      )}
    </li>
  );
}

interface AlertListProps {
  board: AlertBoard;
  acknowledging: string | undefined;
  onAcknowledge: (alert: AlertCard) => void;
}

function AlertList({ board, acknowledging, onAcknowledge }: AlertListProps) {
  return (
    <div className="flex flex-col">
      {board.alerts.length === 0 && board.cluster.length === 0 ? (
        <p className="px-4 pt-4 text-sm font-semibold text-ink">No alerts are firing.</p>
      ) : board.alerts.length === 0 ? null : (
        <ul aria-label="Firing alerts">
          {board.alerts.map((alert) => (
            <AlertRow
              key={alert.id}
              alert={alert}
              acknowledging={acknowledging === alert.id}
              onAcknowledge={onAcknowledge}
            />
          ))}
        </ul>
      )}
      {board.cluster.length === 0 ? null : (
        <ul aria-label="Cluster alerts">
          {board.cluster.map((alert) => (
            <ClusterAlertRow key={`${alert.name}-${alert.since ?? ""}-${alert.summary ?? ""}`} alert={alert} />
          ))}
        </ul>
      )}
      {board.cluster_problem === null ? null : (
        <p className="px-4 pt-3 text-sm text-warn">{board.cluster_problem}</p>
      )}
      <p className="px-4 py-3 text-xs text-muted">{lastChecked(board.checked_at)}</p>
    </div>
  );
}

export function AlertsPanel() {
  const board = useQuery(alertBoardQuery);
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const acknowledge = useMutation({
    mutationFn: (alert: AlertCard) => acknowledgeAlert(alert.id),
    onSuccess: (alert) => {
      showToast(`Acknowledged ${alertName(alert)}.`, "ok");
    },
    onError: (error) => {
      showToast(
        error instanceof StudioApiError ? error.message : "The acknowledgement was not saved. Try again.",
        "err",
      );
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: alertBoardQuery.queryKey }),
  });
  return (
    <Panel id="alerts" title="Firing alerts" flush>
      <QueryStatus query={board} loading="Reading the firing alerts" failure="The alerts could not be read">
        {(data) => (
          <AlertList
            board={data}
            acknowledging={acknowledge.isPending ? acknowledge.variables.id : undefined}
            onAcknowledge={(alert) => {
              acknowledge.mutate(alert);
            }}
          />
        )}
      </QueryStatus>
    </Panel>
  );
}

export function AlertsWarning() {
  const board = useQuery(alertBoardQuery);
  return board.data === undefined ? null : <WarningLine warnings={warningsOf(board.data)} to="#alerts" />;
}
