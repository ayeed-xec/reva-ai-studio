import { IThemeManager } from '@jupyterlab/apputils';

const NAME = '@reva/jupyterlab-theme';

export default {
  id: `${NAME}:plugin`,
  description: 'The REVA AI Studio theme and the slim notebook toolbar.',
  requires: [IThemeManager],
  autoStart: true,
  activate: (app, manager) => {
    manager.register({
      name: 'REVA Studio',
      displayName: 'REVA Studio',
      isLight: true,
      themeScrollbars: false,
      load: () => manager.loadCSS(`${NAME}/index.css`),
      unload: () => Promise.resolve(undefined),
    });
    app.commands.addCommand('reva:add-code-cell', {
      label: 'Add code',
      caption: 'Add a code cell below this one',
      execute: async () => {
        await app.commands.execute('notebook:insert-cell-below');
        await app.commands.execute('notebook:change-cell-to-code');
      },
    });
    app.commands.addCommand('reva:add-text-cell', {
      label: 'Add text',
      caption: 'Add a text cell below this one',
      execute: async () => {
        await app.commands.execute('notebook:insert-cell-below');
        await app.commands.execute('notebook:change-cell-to-markdown');
      },
    });
    const shell = app.shell;
    const slim = () => {
      shell.collapseLeft?.();
      shell.collapseRight?.();
      if (shell.isTopInSimpleModeVisible?.()) {
        shell.toggleTopInSimpleModeVisibility();
      }
      if (shell.isSideTabBarVisible?.('right')) {
        shell.toggleSideTabBarVisibility('right');
      }
    };
    shell.modeChanged?.connect((_, mode) => {
      if (mode === 'single-document') {
        window.setTimeout(slim);
      }
    });
    const notebook = new URLSearchParams(window.location.search).get('notebook');
    void app.restored.then(async () => {
      if (notebook) {
        await app.commands.execute('docmanager:open', { path: notebook, factory: 'Notebook' });
      }
      slim();
    });
  },
};
