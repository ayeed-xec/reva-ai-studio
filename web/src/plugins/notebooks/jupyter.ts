interface ContentsModel {
  content: unknown;
}

interface KernelWidget {
  sessionContext?: { session?: { kernel?: { status?: string } | null } | null };
}

interface JupyterApp {
  commands: { execute: (command: string) => Promise<unknown> };
  shell?: { currentWidget?: KernelWidget | null };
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

export function kernelStatus(frame: HTMLIFrameElement | null): string | null {
  return appIn(frame)?.shell?.currentWidget?.sessionContext?.session?.kernel?.status ?? null;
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

function base64Of(bytes: Uint8Array): string {
  let text = '';
  for (const byte of bytes) {
    text += String.fromCharCode(byte);
  }
  return btoa(text);
}

export async function putFiles(
  frame: HTMLIFrameElement | null,
  files: readonly { path: string; bytes: Uint8Array }[],
): Promise<boolean> {
  const app = appIn(frame);
  if (app === undefined) {
    return false;
  }
  const folders = new Set<string>();
  for (const file of files) {
    const parts = file.path.split('/').slice(0, -1);
    parts.forEach((_, index) => folders.add(parts.slice(0, index + 1).join('/')));
  }
  for (const folder of [...folders].sort()) {
    await app.serviceManager.contents.save(folder, { type: 'directory', format: 'json', content: null });
  }
  for (const file of files) {
    await app.serviceManager.contents.save(file.path, { type: 'file', format: 'base64', content: base64Of(file.bytes) });
  }
  return true;
}

export function byteSize(text: string): number {
  return new TextEncoder().encode(text).length;
}
