import type { StudioPlugin } from '../shell/plugin';
import { chatPlugin } from './chat';
import { homePlugin } from './home';
import { monitoringPlugin } from './monitoring';
import { notificationsPlugin } from './notifications';
import { peoplePlugin } from './people';
import { releasesPlugin } from './releases';

export const plugins: readonly StudioPlugin[] = [homePlugin, chatPlugin, monitoringPlugin, notificationsPlugin, peoplePlugin, releasesPlugin];
