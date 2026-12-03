import type { LibraryTrack } from './libraryApi';

export const trackLabels: Record<LibraryTrack, string> = {
  cpu: 'CPU',
  gpu: 'GPU',
};

export function yearLabel(year: number) {
  return `Year ${String(year)}`;
}

export function slugFromLibraryId(id: string) {
  return id
    .toUpperCase()
    .replace(/[^A-Z0-9-]+/g, '-')
    .replace(/-{2,}/g, '-')
    .replace(/^-+/, '')
    .slice(0, 40)
    .replace(/-+$/, '');
}

export const slugPattern = /^[A-Za-z0-9-]{1,40}$/;

export function libraryLabPath(id: string, version?: number) {
  const path = `/teaching/library/${encodeURIComponent(id)}`;
  return version === undefined ? path : `${path}?version=${String(version)}`;
}

export function libraryComparePath(id: string, from: number, to: number) {
  return `/teaching/library/${encodeURIComponent(id)}/compare?from=${String(from)}&to=${String(to)}`;
}

export function versionParam(value: string | null) {
  if (value === null || !/^\d+$/.test(value)) {
    return null;
  }
  const version = Number(value);
  return Number.isSafeInteger(version) && version > 0 ? version : null;
}
