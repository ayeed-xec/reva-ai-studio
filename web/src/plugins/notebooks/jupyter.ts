interface ContentsModel {
  content: unknown;
}

interface JupyterApp {
  commands: { execute: (command: string) => Promise<unknown> };
  serviceManager: {
    contents: {
      get: (path: string, options: { content: boolean }) => Promise<ContentsModel>;
      save: (path: string, model: { type: string; format: string; content: unknown }) => Promise<unknown>;
    };
  };
}

interface JupyterWindow {
  jupyterapp?: JupyterApp;
}

function appIn(frame: HTMLIFrameElement | null): JupyterApp | undefined {
  return (frame?.contentWindow as JupyterWindow | null | undefined)?.jupyterapp;
}

export async function saveAll(frame: HTMLIFrameElement | null): Promise<boolean> {
  const app = appIn(frame);
  if (app === undefined) {
    return false;
  }
  await app.commands.execute('docmanager:save-all');
  return true;
}

export async function readNotebook(
  frame: HTMLIFrameElement | null,
  path: string,
  saveFirst: boolean,
): Promise<string | null> {
  const app = appIn(frame);
  if (app === undefined) {
    return null;
  }
  if (saveFirst) {
    await app.commands.execute('docmanager:save-all');
  }
  const model = await app.serviceManager.contents.get(path, { content: true });
  return `${JSON.stringify(model.content, null, 1)}\n`;
}

export async function writeNotebook(frame: HTMLIFrameElement | null, path: string, text: string): Promise<boolean> {
  const app = appIn(frame);
  if (app === undefined) {
    return false;
  }
  await app.serviceManager.contents.save(path, { type: 'notebook', format: 'json', content: JSON.parse(text) });
  return true;
}

export function byteSize(text: string): number {
  return new TextEncoder().encode(text).length;
}
