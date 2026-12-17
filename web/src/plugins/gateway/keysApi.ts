import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type HeldAccessKey = Schemas['HeldAccessKey'];
export type AccessKeyState = Schemas['AccessKeyState'];
export type AccessKeySettings = Schemas['AccessKeySettings'];
export type AccessKeySettingsChange = Schemas['AccessKeySettingsChange'];
export type AccessKeyRange = Schemas['AccessKeyRange'];
export type AccessKeyUsageReport = Schemas['AccessKeyUsageReport'];
export type AccessKeyUsage = Schemas['AccessKeyUsage'];

export const keyStates: readonly AccessKeyState[] = ['active', 'expired', 'revoked'];

export const keyStateLabels: Record<AccessKeyState, string> = {
  active: 'Working',
  expired: 'Expired',
  revoked: 'Revoked',
};

const everyKey = ['gateway', 'access-keys', 'all'] as const;

export function everyKeyQuery(state: AccessKeyState | undefined) {
  return queryOptions({
    queryKey: [...everyKey, state ?? 'any'],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/gateway/access-keys/all', { params: { query: state === undefined ? {} : { state } } }),
      ),
  });
}

export const everyKeyScope = { queryKey: everyKey };

export function revokeAnyKey(id: string, reason: string) {
  return completed(
    studioApi.POST('/api/gateway/access-keys/{id}/revoke', { params: { path: { id } }, body: { reason } }),
  );
}

export const keySettingsQuery = queryOptions({
  queryKey: ['gateway', 'access-keys', 'settings'],
  queryFn: () => answerOf(studioApi.GET('/api/gateway/access-keys/settings')),
});

export function saveKeySettings(change: AccessKeySettingsChange) {
  return answerOf(studioApi.PUT('/api/gateway/access-keys/settings', { body: change }));
}

export function keyUsageQuery(from: string | undefined, to: string | undefined) {
  return queryOptions({
    queryKey: ['gateway', 'access-keys', 'usage', from ?? '', to ?? ''],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/gateway/access-keys/usage', {
          params: { query: { ...(from === undefined ? {} : { from }), ...(to === undefined ? {} : { to }) } },
        }),
      ),
  });
}
