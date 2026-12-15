import { queryOptions } from "@tanstack/react-query";
import { answerOf, completed, studioApi } from "../../api/client";
import type { components } from "../../api/schema";

type Schemas = components["schemas"];
export type NotificationPreferences = Schemas["NotificationPreferences"];
export type PreferencesChoice = Schemas["NotificationPreferencesForm"];
export type NotificationChannel = Schemas["NotificationChannel"];
export type NotificationTemplate = Schemas["NotificationTemplate"];
export type NotificationDelivery = Schemas["NotificationDelivery"];
export type DeliveryState = Schemas["DeliveryState"];

export const preferencesQuery = queryOptions({
  queryKey: ["notifications", "preferences"],
  queryFn: () => answerOf(studioApi.GET("/api/notifications/preferences")),
});

export function savePreferences(
  choice: PreferencesChoice,
): Promise<NotificationPreferences> {
  return answerOf(
    studioApi.PUT("/api/notifications/preferences", { body: choice }),
  );
}

export const templatesQuery = queryOptions({
  queryKey: ["notifications", "templates"],
  queryFn: async () =>
    (await answerOf(studioApi.GET("/api/notifications/templates"))).templates,
});

export interface TemplateDraft {
  topic: string;
  subject: string;
  body: string;
}

export function saveTemplate({
  topic,
  subject,
  body,
}: TemplateDraft): Promise<NotificationTemplate> {
  return answerOf(
    studioApi.PUT("/api/notifications/templates/{topic}", {
      params: { path: { topic } },
      body: { subject, body },
    }),
  );
}

export const deliveriesQuery = queryOptions({
  queryKey: ["notifications", "deliveries"],
  queryFn: async () =>
    (await answerOf(studioApi.GET("/api/notifications/deliveries"))).deliveries,
});

export function sendTest(): Promise<Schemas["NotificationTestSent"]> {
  return answerOf(studioApi.POST("/api/notifications/test"));
}

export type NotificationInbox = Schemas["NotificationInbox"];
export type InboxMessage = Schemas["NotificationInboxMessage"];

export const inboxQuery = queryOptions({
  queryKey: ["notifications", "inbox"],
  queryFn: () => answerOf(studioApi.GET("/api/notifications/inbox")),
});

export function markRead(id: string): Promise<void> {
  return completed(
    studioApi.POST("/api/notifications/inbox/{id}/read", {
      params: { path: { id } },
    }),
  );
}
