import { useRights } from "../../shell/useRights";
import { PageHead } from "../../ui/PageHead";
import { AidaptivCard } from "./AidaptivCard";
import { AlertsPanel } from "./AlertsPanel";
import { ClusterSummary } from "./ClusterSummary";
import { DevicesSection } from "./DevicesSection";
import { HistorySection } from "./HistorySection";
import { NodesPanel } from "./NodesPanel";
import { ServingPanel } from "./ServingPanel";
import { WorkloadsPanel } from "./WorkloadsPanel";

export default function MonitoringPage() {
  const rights = useRights();
  return (
    <>
      <PageHead
        title="Monitoring and alerts"
        subtitle="GPU memory and who is using each GPU, memory and CPU on every node, and firing alerts. Read from Prometheus and the cluster every 15 seconds."
      />
      <div className="flex flex-col gap-4">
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
