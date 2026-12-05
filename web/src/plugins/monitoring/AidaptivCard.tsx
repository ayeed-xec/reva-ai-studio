import { useQuery } from "@tanstack/react-query";
import { Link } from "react-router";
import { QueryStatus } from "../../shell/QueryStatus";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { Panel } from "../../ui/Panel";
import { aidaptivCapacityQuery, type ClusterCapacity } from "./api";

function driveSpace(capacity: ClusterCapacity) {
  const reported = capacity.drives.filter(
    (drive) => drive.used_bytes !== null && drive.capacity_bytes !== null,
  );
  if (reported.length === 0) {
    return "Not reported";
  }
  const used = reported.reduce((sum, drive) => sum + (drive.used_bytes ?? 0), 0);
  const size = reported.reduce((sum, drive) => sum + (drive.capacity_bytes ?? 0), 0);
  return size === 0 ? "Not reported" : `${((used / size) * 100).toFixed(0)}% used`;
}

function Summary({ capacity }: { capacity: ClusterCapacity }) {
  const { sessions, slices } = capacity;
  return (
    <div className="flex flex-col gap-3">
      <KpiRow>
        <Kpi
          label="aiDAPTIV sessions free"
          value={`${String(sessions.free)} of ${String(sessions.total)}`}
          progress={
            sessions.total === 0 ? undefined : { value: sessions.in_use, max: sessions.total }
          }
        />
        <Kpi
          label="Researcher server GPU shares"
          value={`${String(slices.free)} of ${String(slices.total)} free`}
          detail={`Model ${String(slices.researcher_model)}, bookings ${String(slices.bookings)}, aiDAPTIV ${String(slices.aidaptiv)}`}
        />
        <Kpi label="Offload drives" value={driveSpace(capacity)} />
      </KpiRow>
      <p className="flex flex-wrap gap-4 text-sm">
        <Link to="/clusterops/sessions">See who holds each session</Link>
        <a href={capacity.dashboard} target="_blank" rel="noreferrer">
          NVMe Offload dashboard in Grafana
        </a>
      </p>
    </div>
  );
}

export function AidaptivCard() {
  const capacity = useQuery(aidaptivCapacityQuery);
  return (
    <Panel title="aiDAPTIV fine-tuning capacity">
      <QueryStatus
        query={capacity}
        loading="Counting the aiDAPTIV sessions"
        failure="The aiDAPTIV capacity could not be read"
      >
        {(current) => <Summary capacity={current} />}
      </QueryStatus>
    </Panel>
  );
}
