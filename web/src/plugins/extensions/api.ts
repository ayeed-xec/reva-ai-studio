import { queryOptions } from '@tanstack/react-query';
import { answerOf, completed, studioApi } from '../../api/client';
import type { components } from '../../api/schema';

type Schemas = components['schemas'];
export type Installation = Schemas['Installation'];
export type InstallationState = Schemas['InstallationState'];
export type InstallationHealth = Schemas['InstallationHealth'];
export type InstallRequest = Schemas['InstallRequest'];
export type Approval = Schemas['Approval'];
export type Credentials = Schemas['InstallationCredentials'];
export type InstallationCall = Schemas['InstallationCall'];
export type AddonPage = Schemas['AddonPage'];
export type FacultyInstallation = Schemas['FacultyInstallation'];

export const installationsQuery = queryOptions({
  queryKey: ['extensions', 'installations'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/extensions/installations'))).installations,
});

export function callsQuery(installationId: string) {
  return queryOptions({
    queryKey: ['extensions', 'installations', installationId, 'calls'],
    queryFn: async () =>
      (
        await answerOf(
          studioApi.GET('/api/extensions/installations/{installation_id}/calls', {
            params: { path: { installation_id: installationId } },
          }),
        )
      ).calls,
  });
}

export const pagesQuery = queryOptions({
  queryKey: ['extensions', 'pages'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/extensions/pages'))).pages,
});

export function install(request: InstallRequest): Promise<Installation> {
  return answerOf(studioApi.POST('/api/extensions/installations', { body: request }));
}

export function installAsFaculty(request: InstallRequest): Promise<FacultyInstallation> {
  return answerOf(studioApi.POST('/api/extensions/faculty-installations', { body: request }));
}

export function approve(installationId: string, permissions: string[]): Promise<Approval> {
  return answerOf(
    studioApi.POST('/api/extensions/installations/{installation_id}/approval', {
      params: { path: { installation_id: installationId } },
      body: { permissions },
    }),
  );
}

export function turnOff(installationId: string): Promise<Installation> {
  return answerOf(
    studioApi.POST('/api/extensions/installations/{installation_id}/turn-off', {
      params: { path: { installation_id: installationId } },
    }),
  );
}

export function turnOn(installationId: string): Promise<Installation> {
  return answerOf(
    studioApi.POST('/api/extensions/installations/{installation_id}/turn-on', {
      params: { path: { installation_id: installationId } },
    }),
  );
}

export function remove(installationId: string): Promise<void> {
  return completed(
    studioApi.DELETE('/api/extensions/installations/{installation_id}', {
      params: { path: { installation_id: installationId } },
    }),
  );
}

export const stateLabels: Record<InstallationState, string> = {
  waiting_for_approval: 'Waiting for approval',
  on: 'On',
  off: 'Off',
};

export const healthLabels: Record<InstallationHealth, string> = {
  unknown: 'Not checked yet',
  responding: 'Responding',
  not_responding: 'Not responding',
};
