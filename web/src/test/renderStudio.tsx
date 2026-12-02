import { render } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { createMemoryRouter } from 'react-router';
import type { ShellNav } from '../api/client';
import { App } from '../app/App';
import { createStudioQueryClient } from '../app/queryClient';
import { studioRoutes } from '../app/router';
import { serveShellNav } from '../mocks/handlers';
import { server } from '../mocks/server';
import type { StudioPlugin } from '../shell/plugin';

interface StudioOptions {
  plugins: readonly StudioPlugin[];
  nav?: ShellNav;
  path?: string;
}

export function renderStudio({ plugins, nav, path = '/' }: StudioOptions) {
  if (nav !== undefined) {
    server.use(serveShellNav(nav));
  }
  const queryClient = createStudioQueryClient();
  queryClient.setDefaultOptions({ queries: { retry: false } });
  const router = createMemoryRouter(studioRoutes(plugins), { initialEntries: [path] });
  const user = userEvent.setup();
  render(<App router={router} queryClient={queryClient} />);
  return { user, router };
}
