export interface StoryChapter {
  id: string;
  title: string;
  summary: string;
}

export interface StoryColumn {
  name: string;
  about: string;
  range: string;
  bars?: readonly number[];
}

export interface StoryFile {
  name: string;
  about: string;
  rows: number;
  unit: string;
  licence: string;
  source: string;
  source_url: string;
  columns: readonly StoryColumn[];
}

export interface StoryCover {
  image: string;
  alt: string;
  caption: string;
}

export interface StoryOption {
  text: string;
  reply: string;
  right: boolean;
}

export type ControlValue = number | string;

export interface StoryControl {
  name: string;
  label: string;
  value: ControlValue;
  unit?: string;
  min?: number;
  max?: number;
  step?: number;
  choices?: readonly { value: ControlValue; label: string }[];
}

interface CellBase {
  id: string;
  chapter: string;
  source: string;
}

export interface TextCell extends CellBase {
  kind: 'text';
}

export interface CodeCell extends CellBase {
  kind: 'code' | 'setup';
  title?: string;
  own?: true;
}

export interface TaskCell extends CellBase {
  kind: 'task';
  title: string;
  check: string;
  success: string;
  hints: readonly string[];
}

export interface QuestionCell extends CellBase {
  kind: 'question';
  prompt: string;
  options: readonly StoryOption[];
}

export interface ExploreCell extends CellBase {
  kind: 'explore';
  function: string;
  title: string;
  unit: string;
  labels?: readonly string[];
  controls: readonly StoryControl[];
}

export type StoryCell = TextCell | CodeCell | TaskCell | QuestionCell | ExploreCell;
export type RunnableCell = CodeCell | TaskCell;
export type WorkCell = RunnableCell | ExploreCell;

export interface RawCell {
  cell_type: string;
  id?: string;
  source: string | readonly string[];
  metadata?: Record<string, unknown>;
  [field: string]: unknown;
}

export interface RawNotebook {
  cells: readonly RawCell[];
  metadata: Record<string, unknown>;
  [field: string]: unknown;
}

export interface Story {
  title: string;
  tagline: string;
  skills: readonly string[];
  minutes: number;
  packages: readonly string[];
  compute?: 'cpu' | 'gpu';
  cover?: StoryCover;
  brief?: string;
  outcome?: string;
  files?: readonly StoryFile[];
  marks?: readonly { criterion: string; points: number }[];
  chapters: readonly StoryChapter[];
  cells: readonly StoryCell[];
  notebook: RawNotebook;
}

export function isRunnable(cell: StoryCell): cell is RunnableCell {
  return cell.kind === 'code' || cell.kind === 'setup' || cell.kind === 'task';
}

export function isOwn(cell: StoryCell) {
  return cell.kind === 'code' && cell.own === true;
}

export function workTitle(cell: WorkCell) {
  return cell.title ?? (isOwn(cell) ? 'Your own cell' : 'Code');
}

export interface OwnCell {
  id: string;
  after: string;
  source: string;
}

export interface Progress {
  own: readonly OwnCell[];
  sources: Record<string, string>;
  answers: Record<string, number>;
  done: Record<string, true>;
  chapter: string | null;
  savedAt: number;
  unsaved: boolean;
}

export const emptyProgress: Progress = { own: [], sources: {}, answers: {}, done: {}, chapter: null, savedAt: 0, unsaved: false };

export function sourceIn(progress: Progress, cell: StoryCell) {
  return progress.own.find(({ id }) => id === cell.id)?.source ?? progress.sources[cell.id] ?? cell.source;
}

export function cellsWithOwn(story: Story, progress: Progress): readonly StoryCell[] {
  return progress.own.length === 0
    ? story.cells
    : story.cells.flatMap((cell): StoryCell[] => [
        cell,
        ...progress.own
          .filter(({ after }) => after === cell.id)
          .map(({ id, source }): CodeCell => ({ kind: 'code', own: true, id, source, chapter: cell.chapter })),
      ]);
}

export function addOwn(own: readonly OwnCell[], after: string, id: string): readonly OwnCell[] {
  const place = own.findIndex((cell) => cell.id === after);
  const neighbour = own[place];
  return neighbour === undefined
    ? [{ id, after, source: '' }, ...own]
    : [...own.slice(0, place + 1), { id, after: neighbour.after, source: '' }, ...own.slice(place + 1)];
}

const OWN_MARK = '# My own cell\n';

export function notebookText(story: Story, progress: Progress) {
  return JSON.stringify({
    ...story.notebook,
    cells: story.notebook.cells.flatMap((cell, index) => {
      const id = story.cells[index]?.id ?? '';
      const source = progress.sources[id];
      return [
        source === undefined ? cell : { ...cell, source },
        ...progress.own
          .filter((own) => own.after === id && own.source.trim() !== '')
          .map((own) => ({
            cell_type: 'code',
            id: own.id,
            metadata: {},
            execution_count: null,
            outputs: [],
            source: `${OWN_MARK}${own.source}`,
          })),
      ];
    }),
  });
}

export function savedWork(story: Story, saved: readonly { kind: string; source: string }[]): Pick<Progress, 'sources' | 'own'> | null {
  const sources: Record<string, string> = {};
  const own: OwnCell[] = [];
  let place = 0;
  for (const [index, { kind, source }] of saved.entries()) {
    const before = story.cells[place - 1];
    if (kind === 'code' && source.startsWith(OWN_MARK) && before !== undefined) {
      own.push({ id: `own-saved-${String(index)}`, after: before.id, source: source.slice(OWN_MARK.length) });
      continue;
    }
    const cell = story.cells[place];
    if (cell === undefined) {
      return null;
    }
    if (isRunnable(cell) && cell.kind !== 'setup' && source !== cell.source) {
      sources[cell.id] = source;
    }
    place += 1;
  }
  return place === story.cells.length ? { sources, own } : null;
}

export function restoredWork(story: Story, text: string): Pick<Progress, 'sources' | 'own'> | null {
  const { cells } = JSON.parse(text) as RawNotebook;
  return savedWork(
    story,
    cells.map((cell) => ({
      kind: cell.cell_type,
      source: typeof cell.source === 'string' ? cell.source : cell.source.join(''),
    })),
  );
}

export function withWork(progress: Progress, work: Pick<Progress, 'sources' | 'own'>): Progress {
  const same = (id: string) => progress.sources[id] === work.sources[id];
  const done = Object.fromEntries(Object.entries(progress.done).filter(([id]) => same(id)));
  return { ...progress, ...work, done };
}

export function chapterSteps(story: Story, chapter: string, progress: Progress) {
  const steps = story.cells.filter(
    (cell) => cell.chapter === chapter && (cell.kind === 'task' || cell.kind === 'code' || cell.kind === 'question'),
  );
  const done = steps.filter((cell) =>
    cell.kind === 'question' ? progress.answers[cell.id] !== undefined : progress.done[cell.id] === true,
  );
  return { done: done.length, total: steps.length };
}

function isDraft(value: unknown): value is Partial<Progress> {
  return typeof value === 'object' && value !== null && 'sources' in value && 'answers' in value && 'done' in value;
}

const draftKey = (person: string, lab: string) => `reva-story:${person}:${lab}`;

export function loadDraft(person: string, lab: string): Progress | null {
  try {
    const text = window.localStorage.getItem(draftKey(person, lab));
    const draft: unknown = text === null ? null : JSON.parse(text);
    return isDraft(draft) ? { ...emptyProgress, ...draft } : null;
  } catch {
    return null;
  }
}

export function saveDraft(person: string, lab: string, progress: Progress) {
  try {
    window.localStorage.setItem(draftKey(person, lab), JSON.stringify(progress));
    return true;
  } catch {
    return false;
  }
}
