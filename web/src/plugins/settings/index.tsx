import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const SignInSettingsPage = lazy(() => import("./SignInSettingsPage"));
const ConnectionsPage = lazy(() => import("./ConnectionsPage"));

export const settingsPlugin: StudioPlugin = {
  id: "settings",
  routes: [
    { path: "admin/settings/sign-in", element: <SignInSettingsPage /> },
    { path: "admin/settings/connections", element: <ConnectionsPage /> },
  ],
  nav: [
    { path: "/admin/settings/sign-in", icon: "key" },
    { path: "/admin/settings/connections", icon: "gpu" },
  ],
};
