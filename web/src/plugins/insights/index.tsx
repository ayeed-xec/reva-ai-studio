import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const InsightsPage = lazy(() => import("./InsightsPage"));

export const insightsPlugin: StudioPlugin = {
  id: "insights",
  routes: [{ path: "insights", element: <InsightsPage /> }],
  nav: [{ path: "/insights", icon: "usage" }],
};
