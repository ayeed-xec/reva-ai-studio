import { lazy } from 'react';
import type { StudioPlugin } from '../../shell/plugin';

const ChatPage = lazy(() => import('./ChatPage'));
const ModelsPage = lazy(() => import('./ModelsPage'));

export const chatPlugin: StudioPlugin = {
  id: 'chat',
  routes: [
    { path: 'chat', element: <ChatPage /> },
    { path: 'models', element: <ModelsPage /> },
  ],
  nav: [
    { path: '/chat', icon: 'chat' },
    { path: '/models', icon: 'models' },
  ],
};
