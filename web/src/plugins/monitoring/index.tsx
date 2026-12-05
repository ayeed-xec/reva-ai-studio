import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const MonitoringPage = lazy(() => import("./MonitoringPage"));
const GpuUsagePage = lazy(() => import("./GpuUsagePage"));

export const monitoringPlugin: StudioPlugin = {
  id: "monitoring",
  routes: [
    { path: "admin/monitoring", element: <MonitoringPage /> },
    { path: "admin/monitoring/usage", element: <GpuUsagePage /> },
  ],
  nav: [{ path: "/admin/monitoring", icon: "pulse" }],
};
