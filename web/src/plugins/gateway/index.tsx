import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const PlaygroundPage = lazy(() => import('./PlaygroundPage'));
const GatewayPage = lazy(() => import('./GatewayPage'));

export const gatewayPlugin: StudioPlugin = {
  id: 'gateway',
  routes: [
    { path: 'playground', element: <PlaygroundPage /> },
    { path: 'admin/gateway', element: <GatewayPage /> },
  ],
  nav: [
    { path: '/playground', icon: 'chat' },
    { path: '/admin/gateway', icon: 'model' },
  ],
};
