import { queryOptions, useQuery } from '@tanstack/react-query';
import { answerOf, studioApi } from '../api/client';
import type { components } from '../api/schema';

export type CurrentUser = components['schemas']['CurrentUser'];

export const currentUserQuery = queryOptions({
  queryKey: ['shell', 'current-user'],
  queryFn: () => answerOf(studioApi.GET('/api/auth/me')),
  staleTime: 60 * 1000,
});

export const adminContactQuery = queryOptions({
  queryKey: ['shell', 'admin-contact'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/admin/contact'))).contact,
  staleTime: 5 * 60 * 1000,
  retry: false,
});

function holds(places: CurrentUser['labs'], id: string, permission: string) {
  return places.some((place) => place.id === id && place.permissions.includes(permission));
}

export function rightsOf(me: CurrentUser | undefined) {
  return {
    loaded: me !== undefined,
    everywhere: (permission: string) => me?.everywhere.includes(permission) ?? false,
    onLab: (permission: string, lab: string) =>
      me !== undefined && (me.everywhere.includes(permission) || holds(me.labs, lab, permission)),
    onBatch: (permission: string, batch: string) =>
      me !== undefined && (me.everywhere.includes(permission) || holds(me.batches, batch, permission)),
    batchesWith: (permission: string) =>
      (me?.batches ?? []).filter((place) => place.permissions.includes(permission)).map((place) => place.id),
  };
}

export type Rights = ReturnType<typeof rightsOf>;

export function useRights() {
  return rightsOf(useQuery(currentUserQuery).data);
}
