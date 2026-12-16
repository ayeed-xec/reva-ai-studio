interface ContentsModel {
  content: unknown;
}

interface CellWidget {
  model: {
    type: string;
    sharedModel: { getSource: () => string; setSource?: (source: string) => void };
    getMetadata?: (key: string) => unknown;
    setMetadata?: (key: string, value: unknown) => void;
  };
  node: HTMLElement;
}

interface KernelWidget {
  sessionContext?: { session?: { kernel?: { status?: string } | null } | null };
  content?: { widgets: readonly CellWidget[]; activeCellIndex: number };
  context?: { model: { dirty: boolean }; contentsModel: { last_modified?: string } | null };
}

interface JupyterApp {
  commands: { execute: (command: string, args?: Record<string, unknown>) => Promise<unknown> };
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

export async function run(frame: HTMLIFrameElement | null, command: string): Promise<boolean> {
  const app = appIn(frame);
  if (app === undefined) {
    return false;
  }
  await app.commands.execute(command);
  return true;
}

export interface SaveState {
  dirty: boolean;
  savedAt: string | null;
}

export function saveState(frame: HTMLIFrameElement | null): SaveState | null {
  const context = appIn(frame)?.shell?.currentWidget?.context;
  if (context === undefined) {
    return null;
  }
  return { dirty: context.model.dirty, savedAt: context.contentsModel?.last_modified ?? null };
}

export interface Heading {
  level: number;
  text: string;
  cell: number;
}

export function headingsOf(sources: readonly { type: string; source: string }[]): Heading[] {
  return sources.flatMap(({ type, source }, cell) =>
    type !== 'markdown'
      ? []
      : source.split('\n').flatMap((line) => {
          const [, marks, text] = /^(#{1,6})\s+(.+?)\s*#*\s*$/.exec(line) ?? [];
          return marks === undefined || text === undefined ? [] : [{ level: marks.length, text, cell }];
        }),
  );
}

export function headings(frame: HTMLIFrameElement | null): Heading[] {
  const cells = appIn(frame)?.shell?.currentWidget?.content?.widgets ?? [];
  return headingsOf(cells.map((cell) => ({ type: cell.model.type, source: cell.model.sharedModel.getSource() })));
}

export function goToCell(frame: HTMLIFrameElement | null, index: number): void {
  const notebook = appIn(frame)?.shell?.currentWidget?.content;
  const cell = notebook?.widgets[index];
  if (notebook === undefined || cell === undefined) {
    return;
  }
  notebook.activeCellIndex = index;
  cell.node.scrollIntoView({ block: 'start', behavior: 'smooth' });
}

interface SavedCell {
  cell_type?: string;
  source?: string | string[];
}

export function toPython(notebook: string): string {
  const cells = (JSON.parse(notebook) as { cells?: SavedCell[] }).cells ?? [];
  return cells
    .map((cell) => {
      const source = Array.isArray(cell.source) ? cell.source.join('') : (cell.source ?? '');
      if (cell.cell_type === 'code') {
        return `# %%\n${source}`;
      }
      const text = source
        .split('\n')
        .map((line) => (line === '' ? '#' : `# ${line}`))
        .join('\n');
      return `# %% [markdown]\n${text}`;
    })
    .join('\n\n')
    .concat('\n');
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

export const AI_METADATA_KEY = 'reva';

export function activeCellSource(frame: HTMLIFrameElement | null): string | null {
  const notebook = appIn(frame)?.shell?.currentWidget?.content;
  const cell = notebook?.widgets[notebook.activeCellIndex];
  return cell === undefined ? null : cell.model.sharedModel.getSource();
}

function isAiWritten(cell: CellWidget): boolean {
  const meta = cell.model.getMetadata?.(AI_METADATA_KEY) as { ai_written?: unknown } | undefined;
  return meta?.ai_written === true;
}

export interface CellCount {
  aiWritten: number;
  total: number;
}

export function cellCount(frame: HTMLIFrameElement | null): CellCount | null {
  const cells = appIn(frame)?.shell?.currentWidget?.content?.widgets;
  if (cells === undefined) {
    return null;
  }
  const code = cells.filter((cell) => cell.model.type === 'code');
  return { aiWritten: code.filter(isAiWritten).length, total: code.length };
}

export async function insertSuggestedCell(frame: HTMLIFrameElement | null, code: string, mark: boolean): Promise<boolean> {
  const app = appIn(frame);
  if (app === undefined) {
    return false;
  }
  await app.commands.execute('notebook:insert-cell-below');
  const notebook = app.shell?.currentWidget?.content;
  const cell = notebook?.widgets[notebook.activeCellIndex];
  if (cell?.model.sharedModel.setSource === undefined) {
    return false;
  }
  cell.model.sharedModel.setSource(code);
  if (mark) {
    cell.model.setMetadata?.(AI_METADATA_KEY, { ai_written: true });
  }
  return true;
}
