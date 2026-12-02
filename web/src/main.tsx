import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { createBrowserRouter } from 'react-router';
import { App } from './app/App';
import { createStudioQueryClient } from './app/queryClient';
import { studioRoutes } from './app/router';
import { plugins } from './plugins';
import './ui/theme.css';

async function startMockApi() {
  if (import.meta.env.MODE === 'mock') {
    const { worker } = await import('./mocks/browser');
    await worker.start({ onUnhandledRequest: 'bypass' });
  }
}

const root = document.getElementById('root');
if (root === null) {
  throw new Error('index.html has no #root element to mount REVA AI Studio into');
}

await startMockApi();

createRoot(root).render(
  <StrictMode>
    <App router={createBrowserRouter(studioRoutes(plugins))} queryClient={createStudioQueryClient()} />
  </StrictMode>,
);
