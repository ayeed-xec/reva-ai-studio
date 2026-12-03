import { queryOptions } from "@tanstack/react-query";
import { answerOf, completed, studioApi } from "../../api/client";
import type { components } from "../../api/schema";

type Schemas = components["schemas"];
export type SignInSettingsView = Schemas["SignInSettingsView"];
export type SignInSettingsForm = Schemas["SignInSettingsForm"];
export type SignInDraft = Schemas["SignInDraft"];
export type SignInMode = Schemas["SignInSettings"]["mode"];
export type ConnectionName = Schemas["ConnectionName"];
export type ConnectionCard = Schemas["ConnectionCard"];
export type ConnectionForm = Schemas["ConnectionForm"];
export type ConnectionCheck = Schemas["ConnectionCheck"];
export type Origin = ConnectionCard["address_from"];

export const signInQuery = queryOptions({
  queryKey: ["settings", "sign-in"],
  queryFn: () => answerOf(studioApi.GET("/api/settings/sign-in")),
});

export function saveSignIn(
  form: SignInSettingsForm,
): Promise<SignInSettingsView> {
  return answerOf(studioApi.PUT("/api/settings/sign-in", { body: form }));
}

export async function startSignInTest(): Promise<string> {
  return (await answerOf(studioApi.POST("/api/settings/sign-in/test"))).open;
}

export function turnOnSignIn(): Promise<SignInSettingsView> {
  return answerOf(studioApi.POST("/api/settings/sign-in/turn-on"));
}

export const connectionsQuery = queryOptions({
  queryKey: ["settings", "connections"],
  queryFn: async () =>
    (await answerOf(studioApi.GET("/api/settings/connections"))).cards,
});

export function saveConnection(
  connection: ConnectionName,
  form: ConnectionForm,
): Promise<ConnectionCard> {
  return answerOf(
    studioApi.PUT("/api/settings/connections/{connection}", {
      params: { path: { connection } },
      body: form,
    }),
  );
}

export function checkConnection(
  connection: ConnectionName,
): Promise<ConnectionCheck> {
  return answerOf(
    studioApi.POST("/api/settings/connections/{connection}/check", {
      params: { path: { connection } },
    }),
  );
}

export function restartStudio(): Promise<void> {
  return completed(studioApi.POST("/api/settings/restart"));
}

export function formatMoment(at: string): string {
  return new Date(at).toLocaleString(undefined, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}

export const originLabels: Record<Origin, string> = {
  file: "From studio.toml",
  studio: "Saved in the studio",
  missing: "Not set",
};
