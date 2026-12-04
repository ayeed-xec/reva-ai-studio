import type { ComponentType } from 'react';
import type { RouteObject } from 'react-router';
import type { IconName } from '../ui/Icon';

export interface NavItem {
  path: string;
  icon: IconName;
}

export interface LabFile {
  path: string;
  bytes: Uint8Array;
}

export interface NotebookPanelProps {
  lab: string;
  onServer: boolean;
  current: () => Promise<string | null>;
  place: (files: readonly LabFile[]) => Promise<boolean>;
}

export interface PluginPanels {
  datasets?: ComponentType;
  notebook?: ComponentType<NotebookPanelProps>;
}

export interface StudioPlugin {
  id: string;
  routes: RouteObject[];
  nav: readonly NavItem[];
  panels?: PluginPanels;
}
