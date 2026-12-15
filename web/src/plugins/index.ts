import type { StudioPlugin } from '../shell/plugin';
import { accessPlugin } from './access';
import { adminPlugin } from './admin';
import { bookingPlugin } from './booking';
import { chatPlugin } from './chat';
import { clusteropsPlugin } from './clusterops';
import { datasetsPlugin } from './datasets';
import { extensionsPlugin } from './extensions';
import { finetunePlugin } from './finetune';
import { gatewayPlugin } from './gateway';
import { gradingPlugin } from './grading';
import { insightsPlugin } from './insights';
import { homePlugin } from './home';
import { kagglePlugin } from './kaggle';
import { labsPlugin } from './labs';
import { modelsPlugin } from './models';
import { monitoringPlugin } from './monitoring';
import { notebooksPlugin } from './notebooks';
import { notificationsPlugin } from './notifications';
import { peoplePlugin, retiredPeoplePlugin } from './people';
import { queuePlugin } from './queue';
import { releasesPlugin } from './releases';
import { settingsPlugin } from './settings';

export const plugins: readonly StudioPlugin[] = [accessPlugin, homePlugin, chatPlugin, gatewayPlugin, labsPlugin, monitoringPlugin, insightsPlugin, notificationsPlugin, peoplePlugin, adminPlugin, gradingPlugin, finetunePlugin, bookingPlugin, clusteropsPlugin, notebooksPlugin, datasetsPlugin, kagglePlugin, modelsPlugin, queuePlugin, settingsPlugin];

export const retiredPlugins: readonly StudioPlugin[] = [extensionsPlugin, releasesPlugin, retiredPeoplePlugin];
