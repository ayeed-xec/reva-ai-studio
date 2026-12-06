import { keepPreviousData, queryOptions, skipToken } from '@tanstack/react-query';
import { answerOf, completed, refusal, StudioApiError, studioApi } from '../../api/client';
import type { components, operations } from '../../api/schema';

type Schemas = components['schemas'];
export type LibraryLabSummary = Schemas['LibraryLabSummary'];
export type LibraryFacets = Schemas['LibraryFacets'];
export type LibraryList = Schemas['LibraryList'];
export type LibraryManifest = Schemas['LibraryManifest'];
export type LibraryLabVersion = Schemas['LibraryLabVersion'];
export type LibraryNotebook = Schemas['LibraryNotebook'];
export type LibraryCell = Schemas['LibraryCell'];
export type LibraryComparison = Schemas['LibraryComparison'];
export type LibraryTrack = Schemas['LibraryTrack'];
export type LibraryStatus = Schemas['LibraryStatus'];
export type LibraryUploadReport = Schemas['LibraryUploadReport'];
export type LibraryUploadedLab = Schemas['LibraryUploadedLab'];
export type LibraryBundleProblem = Schemas['LibraryBundleProblem'];
export type LibraryUpload = Schemas['LibraryUpload'];
export type LabLibrarySource = Schemas['LabLibrarySource'];
export type UseLibraryLab = Schemas['UseLibraryLab'];
export type LibraryLabEdit = Schemas['LibraryLabEdit'];
export type LibraryLabHistory = Schemas['LibraryLabHistory'];
export type LibraryLabEvent = Schemas['LibraryLabEvent'];
export type LibraryFileChange = Schemas['LibraryFileChange'];
export type LibraryDatasetResult = Schemas['LibraryDatasetResult'];

type LibraryQuery = NonNullable<operations['listLibraryLabs']['parameters']['query']>;

export const libraryFilterNames = ['course', 'year', 'track', 'domain', 'level', 'q'] as const;

export type LibraryFilterName = (typeof libraryFilterNames)[number];

export type LibraryFilters = Record<LibraryFilterName, string>;

export const noLibraryFilters: LibraryFilters = { course: '', year: '', track: '', domain: '', level: '', q: '' };

function isTrack(value: string): value is LibraryTrack {
  return value === 'cpu' || value === 'gpu';
}

function libraryQueryOf(filters: LibraryFilters): LibraryQuery {
  const year = Number(filters.year);
  const q = filters.q.trim();
  return {
    ...(filters.course === '' ? {} : { course: filters.course }),
    ...(filters.year !== '' && Number.isInteger(year) ? { year } : {}),
    ...(isTrack(filters.track) ? { track: filters.track } : {}),
    ...(filters.domain === '' ? {} : { domain: filters.domain }),
    ...(filters.level === '' ? {} : { level: filters.level }),
    ...(q === '' ? {} : { q }),
  };
}

export function libraryQuery(filters: LibraryFilters) {
  const query = libraryQueryOf(filters);
  return queryOptions({
    queryKey: ['labs', 'library', 'list', query],
    queryFn: () => answerOf(studioApi.GET('/api/labs/library/labs', { params: { query } })),
    placeholderData: keepPreviousData,
  });
}

export function libraryLabQuery(id: string, version: number) {
  return queryOptions({
    queryKey: ['labs', 'library', 'lab', id, version],
    queryFn: () =>
      answerOf(
        studioApi.GET('/api/labs/library/labs/{id}/versions/{version}', { params: { path: { id, version } } }),
      ),
  });
}

export function libraryComparisonQuery(id: string, versions: { from: number; to: number } | null) {
  return queryOptions({
    queryKey: ['labs', 'library', 'compare', id, versions?.from, versions?.to],
    queryFn:
      versions === null
        ? skipToken
        : () =>
            answerOf(
              studioApi.GET('/api/labs/library/labs/{id}/compare', {
                params: { path: { id }, query: versions },
              }),
            ),
  });
}

export const libraryUploadsQuery = queryOptions({
  queryKey: ['labs', 'library', 'uploads'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/labs/library/bundles'))).uploads,
});

export function copyLibraryLab(id: string, version: number, lab: UseLibraryLab) {
  return answerOf(
    studioApi.POST('/api/labs/library/labs/{id}/versions/{version}/use', {
      params: { path: { id, version } },
      body: lab,
    }),
  );
}

export function libraryHistoryQuery(id: string) {
  return queryOptions({
    queryKey: ['labs', 'library', 'history', id],
    queryFn: () => answerOf(studioApi.GET('/api/labs/library/labs/{id}/history', { params: { path: { id } } })),
  });
}

export function restoreLibraryLab(id: string, version: number) {
  return answerOf(
    studioApi.POST('/api/labs/library/labs/{id}/versions/{version}/restore', { params: { path: { id, version } } }),
  );
}

export function setLibraryLabHidden(id: string, hidden: boolean) {
  return completed(studioApi.PUT('/api/labs/library/labs/{id}/hidden', { params: { path: { id } }, body: { hidden } }));
}

export function addLabDatasets(id: string, version: number) {
  return answerOf(
    studioApi.POST('/api/labs/library/labs/{id}/versions/{version}/datasets', { params: { path: { id, version } } }),
  );
}

export function addLibraryDatasets() {
  return answerOf(studioApi.POST('/api/labs/library/datasets'));
}

export class BundleRefused extends StudioApiError {
  readonly problems: readonly LibraryBundleProblem[];

  constructor(status: number, message: string, problems: readonly LibraryBundleProblem[]) {
    super(status, message);
    this.name = 'BundleRefused';
    this.problems = problems;
  }
}

function problemsOf(body: unknown): LibraryBundleProblem[] | null {
  if (typeof body !== 'object' || body === null) {
    return null;
  }
  const { message, problems } = body as { message?: unknown; problems?: unknown };
  if (typeof message !== 'string' || !Array.isArray(problems)) {
    return null;
  }
  return problems.flatMap((problem: unknown) => {
    if (typeof problem !== 'object' || problem === null) {
      return [];
    }
    const { lab, message: text } = problem as { lab?: unknown; message?: unknown };
    return typeof text === 'string' ? [{ lab: typeof lab === 'string' ? lab : null, message: text }] : [];
  });
}

const tooLarge = 'This file is larger than 100 MB. Split the labs into smaller bundles and upload each one.';

export async function uploadBundle(file: File): Promise<LibraryUploadReport> {
  const response = await fetch(
    new URL(`/api/labs/library/bundles?name=${encodeURIComponent(file.name)}`, window.location.origin),
    {
      method: 'POST',
      headers: { 'content-type': 'application/zip' },
      body: file,
    },
  );
  const body: unknown = await response.json().catch(() => undefined);
  if (response.ok) {
    return body as LibraryUploadReport;
  }
  const problems = problemsOf(body);
  if (response.status === 422 && problems !== null) {
    throw new BundleRefused(response.status, (body as { message: string }).message, problems);
  }
  if (response.status === 413) {
    throw new StudioApiError(413, tooLarge);
  }
  throw refusal(response, body);
}

export async function saveLibraryLab(id: string, edit: LibraryLabEdit) {
  const { data, error, response } = await studioApi.POST('/api/labs/library/labs/{id}/versions', {
    params: { path: { id } },
    body: edit,
  });
  if (response.ok && data !== undefined) {
    return data;
  }
  const problems = problemsOf(error);
  if (response.status === 422 && problems !== null && problems.length > 0) {
    throw new BundleRefused(response.status, (error as { message: string }).message, problems);
  }
  throw refusal(response, error);
}
