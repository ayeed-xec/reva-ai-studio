import { queryOptions, useMutation, useQueryClient } from '@tanstack/react-query';
import { answerOf, completed, refusal, studioApi } from '../../api/client';
import { streamAnswer } from '../../api/stream';
import type { components } from '../../api/schema';

export type NotebookPage = components['schemas']['NotebookPage'];

const WATCH_MS = 5000;

const notebookKey = (lab: string) => ['notebooks', lab] as const;

export function notebookQuery(lab: string) {
  return queryOptions({
    queryKey: notebookKey(lab),
    queryFn: () => answerOf(studioApi.GET('/api/notebooks/labs/{lab}', { params: { path: { lab } } })),
    refetchInterval: (query) => {
      const server = query.state.data?.server;
      return server === 'starting' || server === 'running' ? WATCH_MS : false;
    },
  });
}

export type RuntimeOffer = components['schemas']['NotebookRuntimeOffer'];
export type Machine = components['schemas']['NotebookMachine'];
export type MachineKind = components['schemas']['NotebookMachineKind'];

export interface MachineChoice {
  kind: MachineKind;
  gpu_gb: number | null;
}
type SubmittedNotebook = components['schemas']['Notebook'];

export function useStartNotebook(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (machine?: MachineChoice) =>
      answerOf(
        studioApi.POST('/api/notebooks/labs/{lab}/start', {
          params: { path: { lab } },
          body:
            machine === undefined
              ? {}
              : { runtime: machine.kind, ...(machine.gpu_gb === null ? {} : { gpu_gb: machine.gpu_gb }) },
        }),
      ),
    onSuccess: (page) => {
      queryClient.setQueryData(notebookKey(lab), page);
    },
  });
}

export function useStopNotebook(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: () => completed(studioApi.POST('/api/notebooks/labs/{lab}/stop', { params: { path: { lab } } })),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: notebookKey(lab) }),
  });
}

export type NotebookVersion = components['schemas']['NotebookVersion'];
export type NotebookVersionList = components['schemas']['NotebookVersionList'];
export type NotebookVersionPage = components['schemas']['NotebookVersionPage'];
export type NotebookVersionComparison = components['schemas']['NotebookVersionComparison'];
export type NotebookCell = components['schemas']['NotebookCell'];
export type NotebookCellChange = components['schemas']['NotebookCellChange'];
export type NotebookDiffLine = components['schemas']['NotebookDiffLine'];
export type RestoredNotebookVersion = components['schemas']['RestoredNotebookVersion'];

const versionsKey = (lab: string) => ['notebooks', lab, 'versions'] as const;

export function versionsQuery(lab: string) {
  return queryOptions({
    queryKey: versionsKey(lab),
    queryFn: () => answerOf(studioApi.GET('/api/notebooks/labs/{lab}/versions', { params: { path: { lab } } })),
  });
}

export function versionQuery(lab: string, version: string) {
  return queryOptions({
    queryKey: [...versionsKey(lab), version] as const,
    queryFn: () =>
      answerOf(studioApi.GET('/api/notebooks/labs/{lab}/versions/{version}', { params: { path: { lab, version } } })),
  });
}

export function comparisonQuery(lab: string, older: string, newer: string) {
  return queryOptions({
    queryKey: [...versionsKey(lab), 'compare', older, newer] as const,
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/notebooks/labs/{lab}/versions/compare', {
          params: { path: { lab }, query: { older, newer } },
        }),
      ),
  });
}

export function studentVersionsQuery(lab: string, student: string) {
  return queryOptions({
    queryKey: ['notebooks', lab, 'students', student] as const,
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/notebooks/labs/{lab}/students/{student}/versions', { params: { path: { lab, student } } }),
      ),
  });
}

export function studentVersionQuery(lab: string, student: string, version: string) {
  return queryOptions({
    queryKey: ['notebooks', lab, 'students', student, version] as const,
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/notebooks/labs/{lab}/students/{student}/versions/{version}', {
          params: { path: { lab, student, version } },
        }),
      ),
  });
}

export interface SavingVersion {
  note: string;
  notebook: string | null;
  automatic?: boolean;
}

export function useSaveVersion(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    networkMode: 'always',
    mutationFn: ({ automatic = false, ...body }: SavingVersion) =>
      answerOf(
        studioApi.POST('/api/notebooks/labs/{lab}/versions', {
          params: { path: { lab } },
          body: { ...body, automatic },
        }),
      ),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: versionsKey(lab) }),
  });
}

export interface RestoringVersion {
  version: string;
  notebook: string | null;
}

export function useRestoreVersion(lab: string) {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ version, notebook }: RestoringVersion) =>
      answerOf(
        studioApi.POST('/api/notebooks/labs/{lab}/versions/{version}/restore', {
          params: { path: { lab, version } },
          body: { notebook },
        }),
      ),
    onSuccess: () => queryClient.invalidateQueries({ queryKey: versionsKey(lab) }),
  });
}

export function stopWithNotebook(lab: string, notebook: string | null) {
  return completed(
    studioApi.POST('/api/notebooks/labs/{lab}/stop', { params: { path: { lab } }, body: { notebook } }),
  );
}

export type MyNotebook = components['schemas']['MyNotebook'];

export const myNotebooksQuery = queryOptions({
  queryKey: ['notebooks', 'mine'] as const,
  queryFn: () => answerOf(studioApi.GET('/api/notebooks/mine')),
});

export function isSubmittable(value: unknown): value is SubmittedNotebook {
  return typeof value === 'object' && value !== null && !Array.isArray(value) && 'cells' in value;
}

export function useSubmitSavedNotebook(assignment: string | null) {
  const queryClient = useQueryClient();
  return useMutation({
    networkMode: 'always',
    mutationFn: (notebook: SubmittedNotebook) => {
      if (assignment === null) {
        throw new Error('This lab is not set up for grading yet.');
      }
      return answerOf(
        studioApi.POST('/api/grading/my/assignments/{assignment}/submissions', {
          params: { path: { assignment } },
          body: notebook,
        }),
      );
    },
    onSuccess: () => queryClient.invalidateQueries({ queryKey: ['grading'] }),
  });
}

export type MyAssignment = components['schemas']['MyAssignmentPage'];

const GRADING_WATCH_MS = 5000;

export function labGradingQuery(assignment: string) {
  return queryOptions({
    queryKey: ['grading', 'my', 'assignments', assignment, 'notebook'] as const,
    queryFn: () =>
      answerOf(studioApi.GET('/api/grading/my/assignments/{assignment}', { params: { path: { assignment } } })),
    refetchInterval: (query) =>
      query.state.data?.submissions.some((submission) => submission.state === 'queued') === true
        ? GRADING_WATCH_MS
        : false,
  });
}

export function labFileQuery(lab: string, name: string | null) {
  return queryOptions({
    queryKey: ['notebooks', lab, 'file', name] as const,
    queryFn: async (): Promise<unknown> => {
      const response = await fetch(`${liteBase(lab)}/files/${encodeURIComponent(name ?? '')}`);
      if (!response.ok) {
        throw refusal(response, undefined);
      }
      return response.json();
    },
    enabled: name !== null,
    retry: false,
    staleTime: Infinity,
  });
}

export interface DatasetFile {
  path: string;
  size: number | null;
}

interface ContentsEntry {
  path: string;
  type: string;
  size: number | null;
}

const liteBase = (lab: string) => `/api/notebooks/lite/${lab}`;

async function listing(lab: string, folder: string): Promise<ContentsEntry[]> {
  const response = await fetch(`${liteBase(lab)}/api/contents/${folder}/all.json`);
  if (response.status === 404) {
    return [];
  }
  const body: unknown = await response.json().catch(() => undefined);
  if (!response.ok) {
    throw refusal(response, body);
  }
  return (body as { content: ContentsEntry[] | null }).content ?? [];
}

export async function datasetFiles(lab: string, folder = 'datasets'): Promise<DatasetFile[]> {
  const entries = await listing(lab, folder);
  const nested = await Promise.all(
    entries.map((entry) =>
      entry.type === 'directory' ? datasetFiles(lab, entry.path) : Promise.resolve([{ path: entry.path, size: entry.size }]),
    ),
  );
  return nested.flat();
}

export function datasetFilesQuery(lab: string) {
  return queryOptions({
    queryKey: ['notebooks', lab, 'datasets'] as const,
    queryFn: () => datasetFiles(lab),
  });
}

const PREVIEW_BYTES = 64 * 1024;
const PREVIEW_ROWS = 6;

export function csvRows(text: string, limit: number): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let field = '';
  let quoted = false;
  for (let index = 0; index < text.length && rows.length < limit; index += 1) {
    const char = text.charAt(index);
    if (quoted) {
      if (char === '"' && text[index + 1] === '"') {
        field += '"';
        index += 1;
      } else if (char === '"') {
        quoted = false;
      } else {
        field += char;
      }
    } else if (char === '"') {
      quoted = true;
    } else if (char === ',') {
      row.push(field);
      field = '';
    } else if (char === '\n') {
      row.push(field.replace(/\r$/, ''));
      rows.push(row);
      row = [];
      field = '';
    } else {
      field += char;
    }
  }
  return rows;
}

export async function previewCsv(lab: string, path: string): Promise<string[][]> {
  const response = await fetch(`${liteBase(lab)}/files/${path.split('/').map(encodeURIComponent).join('/')}`);
  if (!response.ok || response.body === null) {
    throw refusal(response, undefined);
  }
  const reader = response.body.getReader();
  const chunks: Uint8Array[] = [];
  let read = 0;
  while (read < PREVIEW_BYTES) {
    const { value, done } = await reader.read();
    if (done) {
      break;
    }
    chunks.push(value);
    read += value.length;
  }
  await reader.cancel().catch(() => undefined);
  const bytes = new Uint8Array(read);
  let offset = 0;
  for (const chunk of chunks) {
    bytes.set(chunk, offset);
    offset += chunk.length;
  }
  const text = new TextDecoder().decode(bytes);
  return csvRows(text.endsWith('\n') ? text : `${text}\n`, PREVIEW_ROWS);
}

export type AskMode = 'explain' | 'hint';

export interface CellError {
  ename: string;
  evalue: string;
  traceback: readonly string[];
}

export interface AskRequest {
  mode: AskMode;
  source: string;
  error: CellError;
}

const ASK_LIMIT = 6000;
const COLOURS = new RegExp(`${String.fromCharCode(27)}\\[[0-9;]*m`, 'g');

function clip(text: string): string {
  return text.length > ASK_LIMIT ? `${text.slice(0, ASK_LIMIT)}\n…` : text;
}

export function askPrompt(title: string, { mode, source, error }: AskRequest): string {
  const traceback = error.traceback.length > 0 ? error.traceback.join('\n') : `${error.ename}: ${error.evalue}`;
  const task =
    mode === 'explain'
      ? 'Explain in plain words what this error means and where in my cell to look. Do not write the corrected code for me.'
      : 'Give me one short hint that points me toward the fix. Do not give me the answer or the corrected code.';
  return [
    `I am working on the lab "${title}". A cell in my notebook raised an error.`,
    task,
    `My cell:\n\`\`\`python\n${clip(source)}\n\`\`\``,
    `The error:\n\`\`\`\n${clip(traceback.replace(COLOURS, ''))}\n\`\`\``,
  ].join('\n\n');
}

export const askModelsQuery = queryOptions({
  queryKey: ['chat', 'models'],
  queryFn: () => answerOf(studioApi.GET('/api/chat/models')),
  staleTime: 60 * 1000,
});

export function askClassModel(
  model: string,
  title: string,
  request: AskRequest,
  onToken: (text: string) => void,
  signal: AbortSignal,
) {
  return streamAnswer(model, [{ role: 'user', content: askPrompt(title, request) }], { onToken, signal });
}

export function isAskRequest(value: unknown): value is AskRequest & { type: 'reva-ask' } {
  if (typeof value !== 'object' || value === null) {
    return false;
  }
  const message = value as { type?: unknown; mode?: unknown; source?: unknown; error?: unknown };
  const error = message.error as { traceback?: unknown } | null | undefined;
  return (
    message.type === 'reva-ask' &&
    (message.mode === 'explain' || message.mode === 'hint') &&
    typeof message.source === 'string' &&
    typeof error === 'object' &&
    error !== null &&
    Array.isArray(error.traceback)
  );
}
