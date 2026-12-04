import { PageHead } from "../../ui/PageHead";
import { AlertsPanel } from "./AlertsPanel";
import { ClusterSummary } from "./ClusterSummary";
import { DevicesSection } from "./DevicesSection";
import { HistorySection } from "./HistorySection";
import { NodesPanel } from "./NodesPanel";
import { ServingPanel } from "./ServingPanel";
import { WorkloadsPanel } from "./WorkloadsPanel";

export default function MonitoringPage() {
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
        <WorkloadsPanel />
        <ServingPanel />
      </div>
    </>
  );
}
