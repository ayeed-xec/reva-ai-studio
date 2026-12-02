import { infiniteQueryOptions, queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type AccessRole = Schemas['AccessRole'];
export type AccessRoleScope = Schemas['AccessRoleScope'];
export type AccessRoleDraft = Schemas['AccessRoleDraft'];
export type AccessRoleEdit = Schemas['AccessRoleEdit'];
export type AccessCataloguePermission = Schemas['AccessCataloguePermission'];
export type AccessAssignment = Schemas['AccessAssignment'];
export type AccessPersonRoles = Schemas['AccessPersonRoles'];
export type AccessNewAssignment = Schemas['AccessNewAssignment'];
export type AccessScope = Schemas['AccessScope'];
export type AccessChange = Schemas['AccessChange'];

export const accessKey = ['access'] as const;

export const rolesQuery = queryOptions({
  queryKey: [...accessKey, 'roles'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/access/roles'))).roles,
});

export const catalogueQuery = queryOptions({
  queryKey: [...accessKey, 'catalogue'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/access/catalogue'))).permissions,
  staleTime: 5 * 60 * 1000,
});

export const peopleQuery = queryOptions({
  queryKey: [...accessKey, 'people'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/access/assignments'))).people,
});

export const historyQuery = infiniteQueryOptions({
  queryKey: [...accessKey, 'history'],
  queryFn: ({ pageParam }) =>
    answerOf(studioApi.GET('/api/access/history', { params: { query: pageParam === '' ? {} : { before: pageParam } } })),
  initialPageParam: '',
  getNextPageParam: (page) => page.next_before ?? undefined,
});

export const batchChoicesQuery = queryOptions({
  queryKey: [...accessKey, 'batches'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/people/cohorts'))).cohorts,
  staleTime: 60 * 1000,
});

export const labChoicesQuery = queryOptions({
  queryKey: [...accessKey, 'labs'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/labs/labs'))).labs,
  staleTime: 60 * 1000,
});

export function createRole(draft: AccessRoleDraft): Promise<AccessRole> {
  return answerOf(studioApi.POST('/api/access/roles', { body: draft }));
}

export function editRole(role: string, edit: AccessRoleEdit): Promise<AccessRole> {
  return answerOf(studioApi.PUT('/api/access/roles/{role}', { params: { path: { role } }, body: edit }));
}

export function deleteRole(role: string): Promise<void> {
  return completed(studioApi.DELETE('/api/access/roles/{role}', { params: { path: { role } } }));
}

export function giveRole(assignment: AccessNewAssignment): Promise<AccessAssignment> {
  return answerOf(studioApi.POST('/api/access/assignments', { body: assignment }));
}

export function removeRole(assignment: string): Promise<void> {
  return completed(studioApi.DELETE('/api/access/assignments/{assignment}', { params: { path: { assignment } } }));
}
