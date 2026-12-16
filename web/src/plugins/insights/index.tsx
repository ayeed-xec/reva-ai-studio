import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const InsightsPage = lazy(() => import("./InsightsPage"));
const WeeklyReportPage = lazy(() => import("./WeeklyReportPage"));
const ClassAnalyticsPage = lazy(() => import("./ClassAnalyticsPage"));

export const insightsPlugin: StudioPlugin = {
  id: "insights",
  routes: [
    { path: "insights", element: <InsightsPage /> },
    { path: "reports/weekly", element: <WeeklyReportPage /> },
    { path: "reports/analytics", element: <ClassAnalyticsPage /> },
  ],
  nav: [
    { path: "/insights", icon: "trend" },
    { path: "/reports/weekly", icon: "report" },
    { path: "/reports/analytics", icon: "bars" },
  ],
};
