import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const SignInSettingsPage = lazy(() => import("./SignInSettingsPage"));
const ConnectionsPage = lazy(() => import("./ConnectionsPage"));
const FeaturesPage = lazy(() => import("./FeaturesPage"));

export const settingsPlugin: StudioPlugin = {
  id: "settings",
  routes: [
    { path: "admin/settings/sign-in", element: <SignInSettingsPage /> },
    { path: "admin/settings/connections", element: <ConnectionsPage /> },
    { path: "admin/settings/features", element: <FeaturesPage /> },
  ],
  nav: [
    { path: "/admin/settings/sign-in", icon: "key" },
    { path: "/admin/settings/connections", icon: "gpu" },
    { path: "/admin/settings/features", icon: "settings" },
  ],
};
