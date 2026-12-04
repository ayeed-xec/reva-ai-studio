import type { StudioPlugin } from '../../shell/plugin';
import { KagglePanel } from './KagglePanel';
import { KaggleRunPanel } from './KaggleRunPanel';

export const kagglePlugin: StudioPlugin = {
  id: 'kaggle',
  routes: [],
  nav: [],
  panels: { datasets: KagglePanel, notebook: KaggleRunPanel },
};
