import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const PlaygroundPage = lazy(() => import('./PlaygroundPage'));
const AccessKeysPage = lazy(() => import('./AccessKeysPage'));
const GatewayPage = lazy(() => import('./GatewayPage'));

export const gatewayPlugin: StudioPlugin = {
  id: 'gateway',
  routes: [
    { path: 'playground', element: <PlaygroundPage /> },
    { path: 'access-keys', element: <AccessKeysPage /> },
    { path: 'admin/gateway', element: <GatewayPage /> },
  ],
  nav: [
    { path: '/playground', icon: 'chat' },
    { path: '/access-keys', icon: 'key' },
    { path: '/admin/gateway', icon: 'model' },
  ],
};
