import type { RouteObject } from 'react-router';
import type { IconName } from '../ui/Icon';

export interface NavItem {
  path: string;
  icon: IconName;
}

export interface StudioPlugin {
  id: string;
  routes: RouteObject[];
  nav: readonly NavItem[];
}
