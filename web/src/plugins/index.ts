import type { StudioPlugin } from '../shell/plugin';
import { adminPlugin } from './admin';
import { bookingPlugin } from './booking';
import { chatPlugin } from './chat';
import { homePlugin } from './home';
import { monitoringPlugin } from './monitoring';
import { peoplePlugin } from './people';
import { releasesPlugin } from './releases';

export const plugins: readonly StudioPlugin[] = [homePlugin, chatPlugin, monitoringPlugin, peoplePlugin, releasesPlugin, adminPlugin, bookingPlugin];
