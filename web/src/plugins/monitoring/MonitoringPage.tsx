import { useRights } from "../../shell/useRights";
import { ButtonLink } from "../../ui/Button";
import { useQuery } from "@tanstack/react-query";
import { PageHead } from "../../ui/PageHead";
import { UpdatedAgo } from "../../ui/UpdatedAgo";
import { overviewQuery } from "./api";
import { AidaptivCard } from "./AidaptivCard";
import { AlertsPanel, AlertsWarning } from "./AlertsPanel";
import { ClusterSummary } from "./ClusterSummary";
import { DevicesSection } from "./DevicesSection";
import { HistorySection } from "./HistorySection";
import { NodesPanel } from "./NodesPanel";
import { ServingPanel } from "./ServingPanel";
import { WorkloadsPanel } from "./WorkloadsPanel";

export default function MonitoringPage() {
  const rights = useRights();
  const overview = useQuery(overviewQuery);
  return (
    <>
      <PageHead
        title="GPU overview"
        subtitle="What each GPU is doing now, and any warnings. Updated every 15 seconds."
        actions={
          <>
            <UpdatedAgo at={overview.dataUpdatedAt} />
            {rights.everywhere("monitoring.view_usage") ? (
              <ButtonLink to="/admin/monitoring/usage">
                GPU usage by person
              </ButtonLink>
            ) : null}
          </>
        }
      />
      <div className="flex flex-col gap-4">
        <AlertsWarning />
        <ClusterSummary />
        <DevicesSection />
        <AlertsPanel />
        <details className="group">
          <summary className="cursor-pointer rounded-box px-1 py-2 text-sm font-semibold text-ink">
            More detail: servers, history charts, running jobs and model speed
          </summary>
          <div className="flex flex-col gap-4 pt-2">
            <NodesPanel />
            <HistorySection />
            {rights.everywhere("clusterops.read") ? <AidaptivCard /> : null}
            <WorkloadsPanel />
            <ServingPanel />
          </div>
        </details>
      </div>
    </>
  );
}
