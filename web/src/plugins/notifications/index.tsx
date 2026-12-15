import { lazy } from "react";
import type { StudioPlugin } from "../../shell/plugin";

const PreferencesPage = lazy(() => import("./PreferencesPage"));
const TemplatesPage = lazy(() => import("./TemplatesPage"));
const DeliveriesPage = lazy(() => import("./DeliveriesPage"));
const MessagesPage = lazy(() => import("./MessagesPage"));

export const notificationsPlugin: StudioPlugin = {
  id: "notifications",
  routes: [
    { path: "settings/notifications", element: <PreferencesPage /> },
    { path: "messages", element: <MessagesPage /> },
    { path: "admin/notifications/templates", element: <TemplatesPage /> },
    { path: "admin/notifications/deliveries", element: <DeliveriesPage /> },
  ],
  nav: [
    { path: "/settings/notifications", icon: "bell" },
    { path: "/messages", icon: "message" },
    { path: "/admin/notifications/templates", icon: "message" },
    { path: "/admin/notifications/deliveries", icon: "send" },
  ],
};
