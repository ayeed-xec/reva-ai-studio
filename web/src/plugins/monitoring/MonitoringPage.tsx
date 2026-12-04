import { useRights } from "../../shell/useRights";
import { PageHead } from "../../ui/PageHead";
import { AidaptivCard } from "./AidaptivCard";
import { AlertsPanel } from "./AlertsPanel";
import { GpuSection } from "./GpuSection";
import { HistorySection } from "./HistorySection";
import { ServingPanel } from "./ServingPanel";
import { WorkloadsPanel } from "./WorkloadsPanel";

export default function MonitoringPage() {
  const rights = useRights();
  return (
    <>
      <PageHead
        title="Monitoring and alerts"
        subtitle="Each GPU unit, the workloads on it, model serving and firing alerts, read from Prometheus and the cluster every 15 seconds."
      />
      <div className="flex flex-col gap-4">
        <AlertsPanel />
        <HistorySection />
        <GpuSection />
        {rights.everywhere("clusterops.read") ? <AidaptivCard /> : null}
        <WorkloadsPanel />
        <ServingPanel />
      </div>
    </>
  );
}
