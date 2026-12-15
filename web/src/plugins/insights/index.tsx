import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const InsightsPage = lazy(() => import("./InsightsPage"));
const WeeklyReportPage = lazy(() => import("./WeeklyReportPage"));

export const insightsPlugin: StudioPlugin = {
  id: "insights",
  routes: [
    { path: "insights", element: <InsightsPage /> },
    { path: "reports/weekly", element: <WeeklyReportPage /> },
  ],
  nav: [
    { path: "/insights", icon: "trend" },
    { path: "/reports/weekly", icon: "report" },
  ],
};
