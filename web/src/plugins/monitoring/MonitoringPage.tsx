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
        subtitle="GPU memory and who is using each GPU, memory and CPU on every node, and firing alerts. Read from Prometheus and the cluster every 15 seconds."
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
        <AlertsPanel />
        <DevicesSection />
        <NodesPanel />
        <HistorySection />
        {rights.everywhere("clusterops.read") ? <AidaptivCard /> : null}
        <WorkloadsPanel />
        <ServingPanel />
      </div>
    </>
  );
}
