import type { StudioPlugin } from '../shell/plugin';
import { adminPlugin } from './admin';
import { chatPlugin } from './chat';
import { homePlugin } from './home';
import { labsPlugin } from './labs';
import { monitoringPlugin } from './monitoring';
import { peoplePlugin } from './people';
import { releasesPlugin } from './releases';

export const plugins: readonly StudioPlugin[] = [homePlugin, chatPlugin, labsPlugin, monitoringPlugin, peoplePlugin, releasesPlugin, adminPlugin];
