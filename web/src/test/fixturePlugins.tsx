import { lazy, type ComponentType } from 'react';
import { vi } from 'vitest';
import type { StudioPlugin } from '../shell/plugin';

export function fixturePlugin(id: string, path: string, heading: string) {
  function FixturePage() {
    return <h1>{heading}</h1>;
  }
  const loadPage = vi.fn(() => Promise.resolve<{ default: ComponentType }>({ default: FixturePage }));
  const Page = lazy(loadPage);
  const plugin: StudioPlugin = {
    id,
    routes: [{ path, element: <Page /> }],
    nav: [{ path, icon: 'home' }],
  };
  return { plugin, loadPage };
}
