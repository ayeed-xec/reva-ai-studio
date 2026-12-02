import { Suspense } from 'react';
import { Outlet } from 'react-router';
import { DeniedState, LoadingState } from '../ui/states';
import { useWorkspace } from './workspace';

export function PluginGate({ pluginId }: { pluginId: string }) {
  const { plugins } = useWorkspace();
  if (!plugins.has(pluginId)) {
    return (
      <DeniedState detail="Your REVA account does not include this area of the studio. If your course needs it, ask your faculty member or the AI Lab administrators to grant access." />
    );
  }
  return (
    <Suspense fallback={<LoadingState label="Loading page" />}>
      <Outlet />
    </Suspense>
  );
}
