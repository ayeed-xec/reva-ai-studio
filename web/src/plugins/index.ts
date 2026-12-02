import type { StudioPlugin } from '../shell/plugin';
import { chatPlugin } from './chat';
import { finetunePlugin } from './finetune';
import { homePlugin } from './home';
import { monitoringPlugin } from './monitoring';
import { peoplePlugin } from './people';
import { releasesPlugin } from './releases';

export const plugins: readonly StudioPlugin[] = [homePlugin, chatPlugin, monitoringPlugin, peoplePlugin, releasesPlugin, finetunePlugin];
