import type { RouteObject } from 'react-router';
import { HelpPage } from '../shell/HelpPage';
import { NotFound } from '../shell/NotFound';
import { PageFailure } from '../shell/PageFailure';
import { PluginGate } from '../shell/PluginGate';
import type { StudioPlugin } from '../shell/plugin';
import { Shell } from '../shell/Shell';

export function studioRoutes(plugins: readonly StudioPlugin[]): RouteObject[] {
  return [
    {
      path: '/',
      element: <Shell plugins={plugins} />,
      errorElement: <PageFailure />,
      children: [
        ...plugins.map((plugin) => ({
          element: <PluginGate pluginId={plugin.id} />,
          errorElement: <PageFailure />,
          children: plugin.routes,
        })),
        { path: 'help', element: <HelpPage /> },
        { path: '*', element: <NotFound /> },
      ],
    },
  ];
}
