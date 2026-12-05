import { Suspense } from 'react';
import { Outlet } from 'react-router';
import { ButtonLink } from '../ui/Button';
import { DeniedState, PageSkeleton } from '../ui/states';
import { audienceOf, deniedDetail, featureOffDetail } from './audience';
import { useWorkspace } from './workspace';

export function PluginGate({ pluginId }: { pluginId: string }) {
  const { plugins, off, person } = useWorkspace();
  if (!plugins.has(pluginId)) {
    if (off.has(pluginId)) {
      const admin = person.roles.includes('Admin');
      return (
        <DeniedState
          title="This feature is turned off"
          detail={featureOffDetail(admin)}
          action={admin ? <ButtonLink to="/admin/settings/features">Open Features</ButtonLink> : undefined}
        />
      );
    }
    return <DeniedState detail={deniedDetail(audienceOf(person.roles))} />;
  }
  return (
    <Suspense fallback={<PageSkeleton label="Loading page" />}>
      <Outlet />
    </Suspense>
  );
}
