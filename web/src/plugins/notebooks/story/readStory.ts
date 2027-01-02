import type { RawCell, RawNotebook, Story, StoryCell, StoryChapter } from './format';

const KEY = 'reva_story';
const FORMAT = 1;
const KINDS = new Set(['text', 'code', 'setup', 'task', 'question', 'explore']);

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function sourceOf(cell: RawCell) {
  return typeof cell.source === 'string' ? cell.source : cell.source.join('');
}

function cellId(cell: { id?: string }, index: number) {
  return cell.id ?? `cell-${String(index)}`;
}

export function readStory(notebook: unknown): Story | null {
  if (!isObject(notebook) || !Array.isArray(notebook.cells) || !isObject(notebook.metadata)) {
    return null;
  }
  const head = notebook.metadata[KEY];
  if (!isObject(head) || head.format !== FORMAT || !Array.isArray(head.chapters) || head.chapters.length === 0) {
    return null;
  }
  const raw = notebook as unknown as RawNotebook;
  const chapters = head.chapters as readonly StoryChapter[];
  const first = chapters[0]?.id ?? '';
  const known = new Set(chapters.map((chapter) => chapter.id));
  let chapter = first;
  const cells = raw.cells.map((cell, index): StoryCell => {
    const meta = cell.metadata?.[KEY];
    const details = isObject(meta) ? meta : {};
    if (typeof details.chapter === 'string' && known.has(details.chapter)) {
      chapter = details.chapter;
    }
    const plainKind = cell.cell_type === 'code' ? 'code' : 'text';
    const kind = typeof details.kind === 'string' && KINDS.has(details.kind) ? details.kind : plainKind;
    return { ...details, kind, chapter, id: cellId(cell, index), source: sourceOf(cell) } as StoryCell;
  });
  return { ...(head as unknown as Omit<Story, 'cells' | 'notebook'>), chapters, cells, notebook: raw };
}
