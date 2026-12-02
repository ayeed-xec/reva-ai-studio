import type { StudioPlugin } from '../shell/plugin';
import { accessPlugin } from './access';
import { adminPlugin } from './admin';
import { bookingPlugin } from './booking';
import { chatPlugin } from './chat';
import { clusteropsPlugin } from './clusterops';
import { finetunePlugin } from './finetune';
import { gatewayPlugin } from './gateway';
import { gradingPlugin } from './grading';
import { homePlugin } from './home';
import { labsPlugin } from './labs';
import { monitoringPlugin } from './monitoring';
import { notebooksPlugin } from './notebooks';
import { notificationsPlugin } from './notifications';
import { peoplePlugin } from './people';
import { queuePlugin } from './queue';
import { releasesPlugin } from './releases';

export const plugins: readonly StudioPlugin[] = [accessPlugin, homePlugin, chatPlugin, gatewayPlugin, labsPlugin, monitoringPlugin, notificationsPlugin, peoplePlugin, releasesPlugin, adminPlugin, gradingPlugin, finetunePlugin, bookingPlugin, clusteropsPlugin, notebooksPlugin, queuePlugin];
