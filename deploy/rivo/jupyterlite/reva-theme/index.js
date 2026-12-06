import { IThemeManager } from '@jupyterlab/apputils';
import { INotebookTracker } from '@jupyterlab/notebook';

const NAME = '@reva/jupyterlab-theme';

const ICONS = {
  run: 'M8 5v14l11-7z',
  up: 'M12 19V5M5 12l7-7 7 7',
  down: 'M12 5v14M19 12l-7 7-7-7',
  delete: 'M5 7h14M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3',
};

function button(label, icon, onClick) {
  const element = document.createElement('button');
  element.type = 'button';
  element.title = label;
  element.setAttribute('aria-label', label);
  element.innerHTML = `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="${ICONS[icon]}"/></svg>`;
  element.addEventListener('click', (event) => {
    event.stopPropagation();
    onClick();
  });
  return element;
}

function errorOf(cell) {
  const outputs = cell.model.outputs;
  for (let index = 0; index < (outputs?.length ?? 0); index += 1) {
    const output = outputs.get(index).toJSON();
    if (output.output_type === 'error') {
      return { ename: output.ename, evalue: output.evalue, traceback: output.traceback };
    }
  }
  return null;
}

function decorate(app, panel) {
  const notebook = panel.content;
  for (const cell of notebook.widgets) {
    if (cell.node.querySelector(':scope > .reva-cell-tools')) {
      continue;
    }
    const act = (command) => {
      notebook.activeCellIndex = notebook.widgets.indexOf(cell);
      void app.commands.execute(command);
    };
    const tools = document.createElement('div');
    tools.className = 'reva-cell-tools';
    tools.append(
      button('Move cell up', 'up', () => act('notebook:move-cell-up')),
      button('Move cell down', 'down', () => act('notebook:move-cell-down')),
      button('Delete cell', 'delete', () => act('notebook:delete-cell')),
    );
    cell.node.append(tools);
    if (cell.model.type !== 'code') {
      continue;
    }
    const run = button('Run this cell', 'run', () => act('notebook:run-cell'));
    run.className = 'reva-run';
    cell.node.append(run);
    const ask = document.createElement('div');
    ask.className = 'reva-ask';
    for (const [mode, label] of [
      ['explain', 'Explain this error'],
      ['hint', 'Hint'],
    ]) {
      const choice = document.createElement('button');
      choice.type = 'button';
      choice.textContent = label;
      choice.addEventListener('click', () => {
        const error = errorOf(cell);
        if (error) {
          window.parent.postMessage(
            { type: 'reva-ask', mode, source: cell.model.sharedModel.getSource(), error },
            window.location.origin,
          );
        }
      });
      ask.append(choice);
    }
    cell.node.append(ask);
    const show = () => {
      ask.hidden = errorOf(cell) === null;
    };
    cell.model.outputs?.changed.connect(show);
    show();
  }
}

export default {
  id: `${NAME}:plugin`,
  description: 'The REVA AI Studio theme, the cell tools and the Ask AI buttons.',
  requires: [IThemeManager, INotebookTracker],
  autoStart: true,
  activate: (app, manager, tracker) => {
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
      for (const side of ['left', 'right']) {
        if (shell.isSideTabBarVisible?.(side)) {
          shell.toggleSideTabBarVisibility(side);
        }
      }
    };
    tracker.widgetAdded.connect((_, panel) => {
      void panel.context.ready.then(() => {
        decorate(app, panel);
        panel.content.model?.cells.changed.connect(() => {
          setTimeout(() => decorate(app, panel));
        });
      });
    });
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
