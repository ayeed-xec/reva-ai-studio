import { queryOptions } from "@tanstack/react-query";
import { answerOf, studioApi } from "../../api/client";
import type { components } from "../../api/schema";
import { formatDateTime } from '../../ui/formatDate';

type Schemas = components["schemas"];
export type SignInSettingsView = Schemas["SignInSettingsView"];
export type SignInSettingsForm = Schemas["SignInSettingsForm"];
export type SignInDraft = Schemas["SignInDraft"];
export type SignInMode = Schemas["SignInSettings"]["mode"];
export type SignInRules = Schemas["SignInRules"];
export type SignInRulesForm = Schemas["SignInRulesForm"];
export type SignInGroupRole = Schemas["SignInGroupRole"];
export type ConnectionName = Schemas["ConnectionName"];
export type ConnectionCard = Schemas["ConnectionCard"];
export type ConnectionForm = Schemas["ConnectionForm"];
export type ConnectionCheck = Schemas["ConnectionCheck"];
export type Origin = ConnectionCard["address_from"];
export type LangfuseView = Schemas["LangfuseView"];
export type LangfuseForm = Schemas["LangfuseForm"];
export type FeatureCard = Schemas["FeatureCard"];
export type FeaturePolicy = Schemas["FeaturePolicy"];
export type FeatureForm = Schemas["FeatureForm"];
export type FeatureSaved = Schemas["FeatureSaved"];
export type FeatureChange = Schemas["FeatureChange"];
export type PolicyValue = Schemas["PolicyValue"];
export type BatchRule = Schemas["BatchRule"];
export type BatchChoice = Pick<Schemas["CohortSummary"], "id" | "name">;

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

export function saveSignInRules(
  form: SignInRulesForm,
): Promise<SignInSettingsView> {
  return answerOf(studioApi.PUT("/api/settings/sign-in/rules", { body: form }));
}

export function mapSignInGroup(
  group: string,
  role: string,
): Promise<SignInSettingsView> {
  return answerOf(
    studioApi.PUT("/api/settings/sign-in/groups/{group}", {
      params: { path: { group } },
      body: { role },
    }),
  );
}

export function unmapSignInGroup(group: string): Promise<SignInSettingsView> {
  return answerOf(
    studioApi.DELETE("/api/settings/sign-in/groups/{group}", {
      params: { path: { group } },
    }),
  );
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

export const langfuseQuery = queryOptions({
  queryKey: ["settings", "langfuse"],
  queryFn: () => answerOf(studioApi.GET("/api/settings/langfuse")),
});

export function saveLangfuse(form: LangfuseForm): Promise<LangfuseView> {
  return answerOf(studioApi.PUT("/api/settings/langfuse", { body: form }));
}

export function checkLangfuse(): Promise<ConnectionCheck> {
  return answerOf(studioApi.POST("/api/settings/langfuse/check"));
}

export function formatMoment(at: string): string {
  return formatDateTime(at);
}

export function originNote(
  from: Origin,
  saved: ConnectionCard["saved"],
): string {
  if (from === "file") {
    return "From the server configuration file. Ask IT to change it there, or save a value here.";
  }
  if (from === "missing") {
    return "Nothing is saved yet.";
  }
  return saved === null
    ? "Saved in the studio."
    : `Saved by ${saved.saved_by} on ${formatMoment(saved.saved_at)}.`;
}

export const featuresQuery = queryOptions({
  queryKey: ["settings", "features"],
  queryFn: async () =>
    (await answerOf(studioApi.GET("/api/settings/features"))).features,
});

export const batchChoicesQuery = queryOptions({
  queryKey: ["settings", "features", "batches"],
  queryFn: async (): Promise<BatchChoice[]> =>
    (await answerOf(studioApi.GET("/api/people/cohorts"))).cohorts.map(
      ({ id, name }) => ({ id, name }),
    ),
});

export function saveFeature(
  feature: string,
  form: FeatureForm,
): Promise<FeatureSaved> {
  return answerOf(
    studioApi.PUT("/api/settings/features/{feature}", {
      params: { path: { feature } },
      body: form,
    }),
  );
}

export async function featureRunningWork(feature: string): Promise<string[]> {
  return (
    await answerOf(
      studioApi.GET("/api/settings/features/{feature}/running-work", {
        params: { path: { feature } },
      }),
    )
  ).work;
}
